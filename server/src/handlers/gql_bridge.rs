//! REST → GraphQL execution bridge: shared by every `handlers/*` module that
//! delegates field selection/execution to the in-process `FinanceSchema`.
//!
//! Mirrors the MCP bridge in `mcp/src/tools/gql.rs`. REST and
//! MCP both splice a validated selection set into a query string, execute
//! against the same shared schema, and map GraphQL errors back to their
//! respective transport's error shape.

use axum::{Json, http::StatusCode, response::IntoResponse};
use tracing::error;

use finance_query_server::graphql;
use finance_query_server::graphql::literals::UnmappedVariant;
use finance_query_server::graphql::pagination::{connection_nodes, connection_page_info};
use finance_query_server::rate_limit::{RATE_LIMITED, RateLimitError};

/// (REST path key, GraphQL field name, VALID fields, composite sub-field map).
pub(crate) type RestTypeSpec = (
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static [(&'static str, &'static str)],
);

/// Build a selection set for a type with composite (object-typed) top-level
/// fields, expanding any composite field with its required nested
/// sub-selection instead of splicing it in bare (invalid GraphQL for a
/// non-scalar field).
pub(crate) fn build_rest_composite_selection(
    fields: Option<&str>,
    valid_fields: &[&str],
    composite_fields: &[(&str, &str)],
) -> String {
    let mut chosen: Vec<&str> = match fields {
        Some(raw) if !raw.trim().is_empty() => raw
            .split(',')
            .map(|s| s.trim())
            .filter(|f| !f.is_empty() && valid_fields.contains(f))
            .collect(),
        _ => valid_fields.to_vec(),
    };
    // Every requested name was unknown: fall back to the full set rather
    // than emitting an empty (syntactically invalid) GraphQL selection.
    if chosen.is_empty() {
        chosen = valid_fields.to_vec();
    }
    let mut sel = String::from("{ ");
    for f in chosen {
        sel.push_str(f);
        if let Some((_, nested)) = composite_fields.iter().find(|(n, _)| *n == f) {
            sel.push(' ');
            sel.push_str(nested);
        }
        sel.push(' ');
    }
    sel.push('}');
    sel
}

// Build a GraphQL selection set from an optional comma-separated `fields` param.
// When `fields` is None, empty, or matches no `valid_fields` entry, selects
// all `valid_fields`: an empty selection set is invalid GraphQL syntax, so a
// caller typo must fall back rather than produce a hard parse error.
pub(crate) fn build_rest_selection(fields: Option<&str>, valid_fields: &[&str]) -> String {
    let requested: Vec<&str> = match fields {
        Some(raw) if !raw.trim().is_empty() => raw
            .split(',')
            .map(|s| s.trim())
            .filter(|f| !f.is_empty() && valid_fields.contains(f))
            .collect(),
        _ => Vec::new(),
    };
    let chosen: &[&str] = if requested.is_empty() {
        valid_fields
    } else {
        &requested
    };
    let mut sel = String::from("{ ");
    for f in chosen {
        sel.push_str(f);
        sel.push(' ');
    }
    sel.push('}');
    sel
}

/// Build a selection set that expands `union_field` into `union_selection`
/// (a union type's inline-fragment set) when requested, prefixed by whichever
/// `leading_scalars` were also requested. Falls back to a flat selection when
/// `union_field` isn't requested.
pub(crate) fn build_rest_union_selection(
    fields: Option<&str>,
    valid_fields: &[&str],
    union_field: &str,
    leading_scalars: &[&str],
    union_selection: &str,
) -> String {
    let top_selection = build_rest_selection(fields, valid_fields);
    if !top_selection.contains(union_field) {
        return top_selection;
    }
    let mut sel = String::from("{ ");
    for f in leading_scalars {
        if top_selection.contains(f) {
            sel.push_str(f);
            sel.push(' ');
        }
    }
    sel.push_str(union_field);
    sel.push(' ');
    sel.push_str(union_selection);
    sel.push_str(" }");
    sel
}

/// Execute a GraphQL query for a REST handler, mapping GraphQL errors back to
/// the correct HTTP status code via the `status` extension `to_gql_error` sets
/// (same taxonomy as `error_response`/`gql_errors_to_mcp`) instead of a blanket
/// 400. Returns the raw (still-enveloped) JSON `data` on success, or a ready
/// `Response` to return directly on error.
pub(crate) async fn execute_gql_rest(
    schema: &graphql::FinanceSchema,
    query: &str,
    variables: async_graphql::Variables,
) -> Result<serde_json::Value, Box<axum::response::Response>> {
    let timer = crate::metrics::GraphqlTimer::new("rest_bridge");
    let response: async_graphql::Response = graphql::execute(
        schema,
        async_graphql::Request::new(query).variables(variables),
    )
    .await;
    timer.observe(response.errors.is_empty());

    if !response.errors.is_empty() {
        let extension = |name: &str| {
            response.errors.iter().find_map(|e| {
                e.extensions
                    .as_ref()
                    .and_then(|ext| ext.get(name))
                    .and_then(|v| serde_json::to_value(v).ok())
                    .and_then(|v| v.as_u64())
            })
        };
        let status = extension("status").map(|s| s as u16);
        let msg: String = response
            .errors
            .iter()
            .map(|e| e.message.as_str())
            .collect::<Vec<_>>()
            .join("; ");
        let http_status = match status {
            Some(s) => StatusCode::from_u16(s).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            None => StatusCode::BAD_REQUEST,
        };
        error!("GraphQL query failed: {}", msg);
        if http_status == StatusCode::TOO_MANY_REQUESTS {
            return Err(Box::new(rate_limited_response(
                msg,
                extension("retryAfter"),
            )));
        }
        let error_body = serde_json::json!({ "error": msg, "status": http_status.as_u16() });
        return Err(Box::new((http_status, Json(error_body)).into_response()));
    }

    Ok(response.data.into_json().unwrap_or(serde_json::Value::Null))
}

/// 429 in the rate limiter's [`RateLimitError`] shape, with `Retry-After` only
/// when the wait is known.
fn rate_limited_response(message: String, retry_after: Option<u64>) -> axum::response::Response {
    let status = StatusCode::TOO_MANY_REQUESTS;
    let body = Json(RateLimitError {
        error: RATE_LIMITED.to_string(),
        status: status.as_u16(),
        message,
        retry_after_seconds: retry_after,
    });
    match retry_after {
        Some(seconds) => (status, [("Retry-After", seconds.to_string())], body).into_response(),
        None => (status, body).into_response(),
    }
}

/// Deserialize a request body by hand so a bad field answers 400, not the 422
/// the `Json` extractor gives a body that fails to deserialize.
pub(crate) fn parse_body<T: serde::de::DeserializeOwned>(
    body: serde_json::Value,
) -> Result<T, Box<axum::response::Response>> {
    serde_json::from_value(body).map_err(|e| {
        let status = StatusCode::BAD_REQUEST;
        let body = serde_json::json!({ "error": e.to_string(), "status": status.as_u16() });
        Box::new((status, Json(body)).into_response())
    })
}

/// Reshape a GraphQL Connection JSON value (`{edges:[{node,...}], pageInfo}`)
/// into REST's legacy bare-array shape when the caller didn't opt into
/// pagination (`paginated = false`), or the new `{items, pageInfo}` envelope
/// when they did (passed `limit`/`cursor`). Keeps existing REST responses
/// byte-identical by default even though every converted field now returns a
/// `Connection` under the hood.
pub(crate) fn unwrap_connection(data: serde_json::Value, paginated: bool) -> serde_json::Value {
    let nodes = connection_nodes(&data);
    if paginated {
        serde_json::json!({ "items": nodes, "pageInfo": connection_page_info(&data) })
    } else {
        serde_json::Value::Array(nodes)
    }
}

/// Render REST's `limit`/`cursor` params as GraphQL `first`/`after` arguments.
/// Empty when the caller opted out of pagination. Callers decide whether to
/// wrap the result in parens or append it to an existing argument list.
pub(crate) fn connection_args(limit: Option<u32>, cursor: Option<&str>) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(limit) = limit {
        args.push(format!("first: {limit}"));
    }
    if let Some(cursor) = cursor {
        args.push(format!(
            "after: \"{}\"",
            crate::graphql::fields::escape_gql_string(cursor)
        ));
    }
    args
}

/// 500 response for a library enum variant the server has no GraphQL literal for.
pub(crate) fn unmapped_variant_response(e: UnmappedVariant) -> axum::response::Response {
    let status = StatusCode::INTERNAL_SERVER_ERROR;
    error!("{e}");
    let body = serde_json::json!({ "error": e.to_string(), "status": status.as_u16() });
    (status, Json(body)).into_response()
}

/// Unwraps a `graphql::literals` mapping, returning the 500 response from the
/// enclosing handler when the variant is unmapped.
macro_rules! gql_literal {
    ($literal:ident, $variant:expr) => {
        match finance_query_server::graphql::literals::$literal($variant) {
            Ok(literal) => literal,
            Err(e) => return super::gql_bridge::unmapped_variant_response(e),
        }
    };
}
pub(crate) use gql_literal;

#[cfg(test)]
mod tests {
    use super::*;

    const VALID: &[&str] = &["symbol", "shortName", "regularMarketPrice"];
    const COMPOSITE: &[(&str, &str)] = &[("meta", "{ currency }")];

    #[tokio::test]
    async fn a_rate_limit_without_a_known_wait_sends_no_retry_delay() {
        let response = rate_limited_response("Rate limited".to_string(), None);

        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert!(response.headers().get("retry-after").is_none());
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            body,
            serde_json::json!({
                "error": "Rate limit exceeded",
                "status": 429,
                "message": "Rate limited",
            })
        );
    }

    #[test]
    fn build_rest_selection_uses_requested_valid_fields() {
        let sel = build_rest_selection(Some("symbol,shortName"), VALID);
        assert!(sel.contains("symbol"));
        assert!(sel.contains("shortName"));
        assert!(!sel.contains("regularMarketPrice"));
    }

    #[test]
    fn build_rest_selection_falls_back_to_all_when_omitted() {
        let sel = build_rest_selection(None, VALID);
        for f in VALID {
            assert!(sel.contains(f));
        }
    }

    #[test]
    fn build_rest_selection_falls_back_to_all_when_every_requested_field_is_unknown() {
        // Regression: previously produced a bare "{ }", which is invalid
        // GraphQL syntax and surfaced as a confusing parser error to callers.
        let sel = build_rest_selection(Some("bogus1,bogus2"), VALID);
        assert_ne!(sel, "{ }");
        for f in VALID {
            assert!(sel.contains(f));
        }
    }

    #[test]
    fn build_rest_composite_selection_falls_back_to_all_when_every_requested_field_is_unknown() {
        let sel = build_rest_composite_selection(Some("nope,also_nope"), VALID, COMPOSITE);
        assert_ne!(sel, "{ }");
        for f in VALID {
            assert!(sel.contains(f));
        }
    }
}

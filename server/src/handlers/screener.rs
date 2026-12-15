use async_graphql::Variables;
use axum::{
    extract::{Extension, Path, Query},
    http::StatusCode,
    response::{IntoResponse, Json},
};
use finance_query::Screener;
use finance_query_server::graphql::{
    self,
    fields::{
        CUSTOM_SCREENER_COMPOSITE_FIELDS, GQL_CUSTOM_SCREENER_VALID_FIELDS,
        GQL_SCREENER_QUOTE_FIELDS, GQL_SCREENER_RESULTS_VALID_FIELDS,
        SCREENER_RESULTS_COMPOSITE_FIELDS, unwrap_field,
    },
};
use finance_query_server::params::{CustomScreenerRequest, ScreenerFieldsQuery, ScreenersQuery};
use finance_query_server::services;
use tracing::info;

use super::gql_bridge::{
    build_rest_composite_selection, execute_gql_rest, gql_literal, parse_body,
};
use super::support::parse_format;

/// Names usable in `fields` to narrow each quote, taken from the quote selection.
fn quote_field_names() -> impl Iterator<Item = &'static str> {
    GQL_SCREENER_QUOTE_FIELDS
        .split_whitespace()
        .filter(|t| *t != "{" && *t != "}")
}

/// Selection for a screener response. `fields` may name result fields
/// (`quotes`, `total`) or per-quote fields (`symbol`); per-quote names narrow
/// the `quotes` objects, and imply `quotes` when no result field is named.
fn build_screener_selection(fields: Option<&str>) -> String {
    let requested: Vec<&str> = fields
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|f| !f.is_empty())
        .collect();
    let quote_fields: Vec<&str> = requested
        .iter()
        .copied()
        .filter(|f| quote_field_names().any(|q| q == *f))
        .collect();
    if quote_fields.is_empty() {
        return build_rest_composite_selection(
            fields,
            GQL_SCREENER_RESULTS_VALID_FIELDS,
            SCREENER_RESULTS_COMPOSITE_FIELDS,
        );
    }

    let mut result_fields: Vec<&str> = requested
        .iter()
        .copied()
        .filter(|f| GQL_SCREENER_RESULTS_VALID_FIELDS.contains(f) && *f != "quotes")
        .collect();
    result_fields.insert(0, "quotes");
    let body: Vec<String> = result_fields
        .iter()
        .map(|f| match *f {
            "quotes" => format!("quotes {{ {} }}", quote_fields.join(" ")),
            other => other.to_string(),
        })
        .collect();
    format!("{{ {} }}", body.join(" "))
}

/// GET /v2/screeners/{screener}
///
/// Path params:
/// - `screener`: One of 15 predefined screener identifiers (kebab-case)
///   - Equity: aggressive-small-caps, day-gainers, day-losers, growth-technology-stocks,
///     most-actives, most-shorted-stocks, small-cap-gainers, undervalued-growth-stocks,
///     undervalued-large-caps
///   - Fund: conservative-foreign-funds, high-yield-bond, portfolio-anchors,
///     solid-large-growth-funds, solid-midcap-growth-funds, top-mutual-funds
///
/// Query: `count` (u32, default 25, max 250), `offset` (u32, default 0), `format` (raw|pretty|both), `fields` (comma-separated)
pub(crate) async fn get_screeners(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Path(screener): Path<Screener>,
    Query(params): Query<ScreenersQuery>,
) -> impl IntoResponse {
    let gql_type = screener.as_scr_id().to_uppercase();
    let gql_format = gql_literal!(value_format, parse_format(params.format));
    let selection = build_screener_selection(params.fields.as_deref());

    let query = format!(
        "query {{ screener(screener: {}, count: {}, offset: {}, format: {}) {} }}",
        gql_type, params.count, params.offset, gql_format, selection
    );

    info!(
        "Fetching {:?} screener (count={}, offset={}, format={:?}, fields={:?})",
        screener, params.count, params.offset, params.format, params.fields
    );

    let data = match execute_gql_rest(&schema, &query, Variables::default()).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };
    (StatusCode::OK, Json(unwrap_field(data, "screener"))).into_response()
}

/// GET /v2/screeners/fields
///
/// Query: `quoteType` (equity|mutualfund, default equity)
///
/// Lists every field, operator and allowed value `POST /v2/screeners/custom` accepts.
pub(crate) async fn get_screener_fields(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Query(params): Query<ScreenerFieldsQuery>,
) -> impl IntoResponse {
    let variables = Variables::from_json(
        serde_json::json!({ "quoteType": services::screener::gql_quote_type(params.quote_type) }),
    );
    let query = "query($quoteType: GqlScreenerQuoteType) { screenerFields(quoteType: $quoteType) { quoteType maxSize fields { name kind description unit operators values } } }";
    let data = match execute_gql_rest(&schema, query, variables).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };
    (StatusCode::OK, Json(unwrap_field(data, "screenerFields"))).into_response()
}

/// POST /v2/screeners/custom
///
/// Execute a custom screener query with a boolean filter tree.
///
/// Request body:
/// ```json
/// {
///   "quoteType": "equity",
///   "size": 25,
///   "offset": 0,
///   "sort": {"field": "marketCap", "order": "desc"},
///   "columns": ["returnOnEquity"],
///   "filter": {"and": [
///     {"field": "region", "op": "is", "value": "US"},
///     {"or": [
///       {"field": "peRatio", "op": "between", "value": [10, 25]},
///       {"field": "forwardDividendYield", "op": "gt", "value": 3}
///     ]}
///   ]},
///   "format": "raw",
///   "fields": "rows,total"
/// }
/// ```
pub(crate) async fn post_custom_screener(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Json(body): Json<serde_json::Value>,
) -> impl IntoResponse {
    let body: CustomScreenerRequest = match parse_body(body) {
        Ok(body) => body,
        Err(resp) => return *resp,
    };
    let gql_format = gql_literal!(value_format, parse_format(body.format));
    let selection = build_rest_composite_selection(
        body.fields.as_deref(),
        GQL_CUSTOM_SCREENER_VALID_FIELDS,
        CUSTOM_SCREENER_COMPOSITE_FIELDS,
    );
    let variables = Variables::from_json(serde_json::json!({
        "input": {
            "quoteType": services::screener::gql_quote_type(body.quote_type),
            "size": body.size,
            "offset": body.offset,
            "sort": services::screener::gql_sort(body.sort),
            "columns": body.columns,
            "filter": body.filter,
        }
    }));
    let query = format!(
        "query($input: GqlCustomScreenerInput!) {{ customScreener(input: $input, format: {}) {} }}",
        gql_format, selection
    );

    info!("Executing custom screener (size={:?})", body.size);

    let data = match execute_gql_rest(&schema, &query, variables).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };
    (StatusCode::OK, Json(unwrap_field(data, "customScreener"))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_serialized_library_query_is_a_valid_body() {
        let query = finance_query::EquityScreenerQuery::new().count(50).unwrap();
        let Ok(body) = parse_body::<CustomScreenerRequest>(serde_json::to_value(&query).unwrap())
        else {
            panic!("rejected a serialized query");
        };
        assert_eq!(body.size, Some(50));
    }

    #[test]
    fn a_bad_body_format_is_a_400_naming_the_field() {
        let resp = parse_body::<CustomScreenerRequest>(serde_json::json!({"format": "bogus"}))
            .err()
            .expect("rejected");
        assert_eq!(resp.status(), axum::http::StatusCode::BAD_REQUEST);
    }

    #[test]
    fn omitted_fields_select_the_whole_result() {
        let sel = build_screener_selection(None);
        assert!(sel.contains("quotes {"));
        assert!(sel.contains("regularMarketPrice"));
        assert!(sel.contains("total"));
    }

    #[test]
    fn per_quote_fields_narrow_the_quotes() {
        let sel = build_screener_selection(Some("symbol,regularMarketPrice"));
        assert_eq!(sel, "{ quotes { symbol regularMarketPrice } }");
    }

    #[test]
    fn result_fields_ride_along_with_per_quote_fields() {
        let sel = build_screener_selection(Some("symbol,total"));
        assert_eq!(sel, "{ quotes { symbol } total }");
    }

    #[test]
    fn result_fields_alone_keep_the_full_quote_selection() {
        let sel = build_screener_selection(Some("quotes,total"));
        assert!(sel.contains("shortName"));
        assert!(sel.contains("total"));
    }

    #[test]
    fn unknown_fields_fall_back_to_the_whole_result() {
        assert_eq!(
            build_screener_selection(Some("nope")),
            build_screener_selection(None)
        );
    }
}

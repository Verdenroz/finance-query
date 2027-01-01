use async_graphql::connection::{CursorType, OpaqueCursor};
use finance_query::TimeRange;
use finance_query_server::graphql::FinanceSchema;
use rmcp::{ErrorData as McpError, model::CallToolResult};
use serde_json::{Value, json};

use crate::error::{invalid_params, ser_err};
use crate::tools::gql::{
    DEFAULT_MCP_PAGE_SIZE, DIVIDENDS_COMPOSITE_FIELDS, GQL_DIVIDENDS_DEFAULT_FIELDS,
    GQL_DIVIDENDS_VALID_FIELDS, build_connection_selection, build_paginated_composite_selection,
    connection_nodes, execute_query, gql_string_list_literal, parse_fields, unwrap_field,
    unwrap_ticker_field, wrap_nested_connection,
};
use crate::tools::helpers::split_symbols;

/// Both paths default to every dividend on record.
const DEFAULT_RANGE: TimeRange = TimeRange::Max;

/// Accepts one or more comma-separated symbols: a single symbol returns the
/// flat shape with dividend `analytics` (CAGR, average payment, etc.) and
/// paginated dividend history; multiple symbols return the batch
/// `{dividends, errors}` shape (dividend entries only, no per-symbol analytics
/// since the underlying batch query doesn't compute it).
pub async fn get_dividends(
    schema: &FinanceSchema,
    symbols: String,
    range: Option<TimeRange>,
    fields: Option<String>,
    limit: Option<u32>,
    cursor: Option<String>,
) -> Result<CallToolResult, McpError> {
    let syms = split_symbols(&symbols)?;
    if syms.len() == 1 {
        get_one_dividends(
            schema,
            syms.into_iter().next().unwrap(),
            range,
            fields,
            limit,
            cursor,
        )
        .await
    } else {
        get_many_dividends(schema, syms, range, fields, limit, cursor).await
    }
}

/// Build the `dividends(...)` selection for the single-symbol path: the
/// `dividends` list is the one paginated composite field, everything else
/// (e.g. `analytics`) uses the plain default/valid field lists.
fn build_dividends_selection(
    field_list: Option<&[String]>,
    limit: u32,
    cursor: Option<&str>,
) -> String {
    let dividends_item_selection = DIVIDENDS_COMPOSITE_FIELDS
        .iter()
        .find(|(name, _)| *name == "dividends")
        .map(|(_, sel)| *sel)
        .unwrap_or("{ timestamp amount }");
    let fields_csv = field_list.map(|fs| fs.join(","));
    build_paginated_composite_selection(
        fields_csv.as_deref(),
        GQL_DIVIDENDS_VALID_FIELDS,
        GQL_DIVIDENDS_DEFAULT_FIELDS,
        DIVIDENDS_COMPOSITE_FIELDS,
        "dividends",
        dividends_item_selection,
        Some(limit),
        cursor,
    )
}

async fn get_one_dividends(
    schema: &FinanceSchema,
    symbol: String,
    range: Option<TimeRange>,
    fields: Option<String>,
    limit: Option<u32>,
    cursor: Option<String>,
) -> Result<CallToolResult, McpError> {
    let field_list = parse_fields(fields);
    let selection = build_dividends_selection(
        field_list.as_deref(),
        limit.unwrap_or(DEFAULT_MCP_PAGE_SIZE),
        cursor.as_deref(),
    );
    let gql_range = crate::tools::helpers::range_to_gql(range.unwrap_or(DEFAULT_RANGE))?;

    let query = format!(
        "query GetDivs($symbol: String!) {{ ticker(symbol: $symbol) {{ dividends(range: {gql_range}) {selection} }} }}"
    );
    let mut variables = async_graphql::Variables::default();
    variables.insert(async_graphql::Name::new("symbol"), symbol.into());

    let json = execute_query(schema, &query, variables).await?;
    let data = wrap_nested_connection(unwrap_ticker_field(json, "dividends"), "dividends");
    let text = serde_json::to_string(&data).map_err(ser_err)?;
    Ok(CallToolResult::success(vec![
        rmcp::model::ContentBlock::text(text),
    ]))
}

/// Build the selection for a batch dividends response: `dividends` is a
/// connection of `{ symbol [dividends { timestamp amount }] }` nodes, and the
/// nested `dividends` block is left out entirely when not requested.
fn build_batch_dividends_selection(want_dividends: bool) -> String {
    let mut node = String::from("{ symbol ");
    if want_dividends {
        node.push_str("dividends { timestamp amount } ");
    }
    node.push('}');
    build_connection_selection(&node)
}

fn batch_dividends_query(
    syms: &[String],
    range: Option<TimeRange>,
    fields: Option<String>,
) -> Result<String, McpError> {
    let gql_range = crate::tools::helpers::range_to_gql(range.unwrap_or(DEFAULT_RANGE))?;

    let field_list = parse_fields(fields);
    // Only `symbol` alone leaves the dividends out; any other name keeps them.
    let want_dividends =
        field_list.is_none_or(|fs| fs.is_empty() || fs.iter().any(|f| f != "symbol"));
    let selection = build_batch_dividends_selection(want_dividends);

    let syms_literal = gql_string_list_literal(syms);

    Ok(format!(
        "query {{ dividendsBatch(symbols: [{}], range: {gql_range}) {{ dividends {} errors {{ symbol message }} }} }}",
        syms_literal, selection
    ))
}

/// The offset a page resumes from: the item after `cursor`.
fn page_start(cursor: Option<&str>) -> Result<usize, McpError> {
    cursor.map_or(Ok(0), |cursor| {
        OpaqueCursor::<usize>::decode_cursor(cursor)
            .map(|OpaqueCursor(offset)| offset.saturating_add(1))
            .map_err(|e| invalid_params(format!("Invalid cursor: {e}")))
    })
}

fn page_dividends(all: &[Value], start: usize, limit: usize) -> Value {
    let items: Vec<Value> = all.iter().skip(start).take(limit).cloned().collect();
    let end = start.saturating_add(items.len());
    let end_cursor = (!items.is_empty()).then(|| OpaqueCursor(end - 1).encode_cursor());
    json!({
        "items": items,
        "pageInfo": { "hasNextPage": end < all.len(), "endCursor": end_cursor },
    })
}

/// The batch query returns each symbol's dividends as a plain list, so they
/// are paged here with the same cursors the single-symbol query issues.
fn page_batch_dividends(mut data: Value, start: usize, limit: usize) -> Value {
    if let Some(conn) = data.get("dividends") {
        let mut items = connection_nodes(conn);
        for item in &mut items {
            if let Some(all) = item.get("dividends").and_then(Value::as_array) {
                item["dividends"] = page_dividends(all, start, limit);
            }
        }
        data["dividends"] = Value::Array(items);
    }
    data
}

async fn get_many_dividends(
    schema: &FinanceSchema,
    syms: Vec<String>,
    range: Option<TimeRange>,
    fields: Option<String>,
    limit: Option<u32>,
    cursor: Option<String>,
) -> Result<CallToolResult, McpError> {
    let start = page_start(cursor.as_deref())?;
    let query = batch_dividends_query(&syms, range, fields)?;
    let json = execute_query(schema, &query, async_graphql::Variables::default()).await?;
    let data = unwrap_field(json, "dividendsBatch");
    let limit = limit.unwrap_or(DEFAULT_MCP_PAGE_SIZE) as usize;
    let data = page_batch_dividends(data, start, limit);
    let text = serde_json::to_string(&data).map_err(ser_err)?;
    Ok(CallToolResult::success(vec![
        rmcp::model::ContentBlock::text(text),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(names: &[&str]) -> Vec<String> {
        names.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn batch_fields_naming_dividend_fields_keep_the_dividends() {
        let query =
            batch_dividends_query(&fields(&["AAPL"]), None, Some("amount".to_string())).unwrap();
        assert!(query.contains("dividends { timestamp amount }"), "{query}");
    }

    #[test]
    fn batch_dividends_default_to_the_full_history() {
        let query = batch_dividends_query(&fields(&["AAPL", "KO"]), None, None).unwrap();
        assert!(query.contains("range: MAX"), "{query}");
    }

    fn batch_response(count: usize) -> Value {
        let dividends: Vec<Value> = (0..count).map(|i| json!({"timestamp": i})).collect();
        json!({
            "dividends": {"edges": [{"node": {"symbol": "KO", "dividends": dividends}}]},
            "errors": [],
        })
    }

    #[test]
    fn batch_dividends_are_capped_per_symbol_with_page_info() {
        let data = page_batch_dividends(batch_response(30), 0, 25);
        let list = &data["dividends"][0]["dividends"];

        assert_eq!(list["items"].as_array().map(Vec::len), Some(25), "{data}");
        assert_eq!(list["pageInfo"]["hasNextPage"], true);
        assert_eq!(
            list["pageInfo"]["endCursor"],
            OpaqueCursor(24usize).encode_cursor()
        );
    }

    #[test]
    fn batch_dividends_cursor_resumes_after_its_offset() {
        let cursor = OpaqueCursor(24usize).encode_cursor();
        let data = page_batch_dividends(batch_response(30), page_start(Some(&cursor)).unwrap(), 25);
        let list = &data["dividends"][0]["dividends"];

        assert_eq!(list["items"][0]["timestamp"], 25, "{data}");
        assert_eq!(list["pageInfo"]["hasNextPage"], false);
    }

    #[test]
    fn a_malformed_batch_cursor_is_invalid_params() {
        let err = page_start(Some("not a cursor")).unwrap_err();
        assert_eq!(err.code, rmcp::model::ErrorCode::INVALID_PARAMS);
    }

    #[test]
    fn batch_dividends_with_empty_fields_keep_the_dividends() {
        let query = batch_dividends_query(&fields(&["AAPL"]), None, Some(String::new())).unwrap();
        assert!(query.contains("dividends { timestamp amount }"), "{query}");
    }

    fn batch_response(count: usize) -> Value {
        let dividends: Vec<Value> = (0..count).map(|i| json!({"timestamp": i})).collect();
        json!({
            "dividends": {"edges": [{"node": {"symbol": "KO", "dividends": dividends}}]},
            "errors": [],
        })
    }

    #[test]
    fn batch_dividends_are_capped_per_symbol_with_page_info() {
        let data = page_batch_dividends(batch_response(30), 0, 25);
        let list = &data["dividends"][0]["dividends"];

        assert_eq!(list["items"].as_array().map(Vec::len), Some(25), "{data}");
        assert_eq!(list["pageInfo"]["hasNextPage"], true);
        assert_eq!(
            list["pageInfo"]["endCursor"],
            OpaqueCursor(24usize).encode_cursor()
        );
    }

    #[test]
    fn batch_dividends_cursor_resumes_after_its_offset() {
        let cursor = OpaqueCursor(24usize).encode_cursor();
        let data = page_batch_dividends(batch_response(30), page_start(Some(&cursor)).unwrap(), 25);
        let list = &data["dividends"][0]["dividends"];

        assert_eq!(list["items"][0]["timestamp"], 25, "{data}");
        assert_eq!(list["pageInfo"]["hasNextPage"], false);
    }

    #[test]
    fn a_malformed_batch_cursor_is_invalid_params() {
        let err = page_start(Some("not a cursor")).unwrap_err();
        assert_eq!(err.code, rmcp::model::ErrorCode::INVALID_PARAMS);
    }

    #[test]
    fn build_dividends_selection_defaults_include_dividends_and_analytics() {
        let selection = build_dividends_selection(None, 25, None);

        assert!(selection.contains("dividends"));
        assert!(selection.contains("analytics"));
        assert!(selection.contains("edges"));
        assert!(selection.contains("pageInfo"));
        assert!(selection.contains("first: 25"));
    }

    #[test]
    fn build_dividends_selection_includes_cursor_when_present() {
        let selection = build_dividends_selection(None, 10, Some("abc123"));

        assert!(selection.contains("first: 10"));
        assert!(selection.contains("after: \"abc123\""));
    }

    #[test]
    fn build_dividends_selection_respects_explicit_field_list() {
        let requested = fields(&["analytics"]);
        let selection = build_dividends_selection(Some(&requested), 25, None);

        assert!(selection.contains("analytics"));
        assert!(selection.contains("totalPaid"));
        assert!(!selection.contains("edges"));
    }

    #[test]
    fn build_batch_dividends_selection_includes_dividends_block_when_requested() {
        let selection = build_batch_dividends_selection(true);

        assert_eq!(
            selection,
            "{ edges { node { symbol dividends { timestamp amount } } } pageInfo { hasNextPage endCursor } }"
        );
    }

    #[test]
    fn build_batch_dividends_selection_omits_dividends_block_when_not_requested() {
        let selection = build_batch_dividends_selection(false);

        assert_eq!(
            selection,
            "{ edges { node { symbol } } pageInfo { hasNextPage endCursor } }"
        );
    }
}

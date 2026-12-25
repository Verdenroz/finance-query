use finance_query::{LookupType, Screener};
use finance_query_server::graphql::{
    FinanceSchema,
    fields::{CUSTOM_SCREENER_COMPOSITE_FIELDS, GQL_CUSTOM_SCREENER_VALID_FIELDS},
};
use finance_query_server::limits::MAX_SEARCH_RESULTS;
use finance_query_server::services;
use rmcp::{ErrorData as McpError, model::CallToolResult};
use serde_json::{Value, json};

use crate::error::ser_err;
use crate::tools::gql::{
    DEFAULT_MCP_PAGE_SIZE, GQL_CUSTOM_SCREENER_DEFAULT_FIELDS, GQL_LOOKUP_RESULTS_DEFAULT_FIELDS,
    GQL_LOOKUP_RESULTS_VALID_FIELDS, GQL_SCREENER_RESULTS_DEFAULT_FIELDS,
    GQL_SCREENER_RESULTS_VALID_FIELDS, GQL_SEARCH_RESULTS_DEFAULT_FIELDS,
    GQL_SEARCH_RESULTS_VALID_FIELDS, LOOKUP_RESULTS_COMPOSITE_FIELDS,
    SCREENER_RESULTS_COMPOSITE_FIELDS, SEARCH_RESULTS_COMPOSITE_FIELDS,
    build_paginated_composite_selection, build_type_spec_selection, execute_query, parse_fields,
    unwrap_field, wrap_nested_connection,
};

fn lookup_type_to_gql(lookup_type: LookupType) -> &'static str {
    match lookup_type {
        LookupType::All => "ALL",
        LookupType::Equity => "EQUITY",
        LookupType::MutualFund => "MUTUAL_FUND",
        LookupType::Etf => "ETF",
        LookupType::Index => "INDEX",
        LookupType::Future => "FUTURE",
        LookupType::Currency => "CURRENCY",
        LookupType::Cryptocurrency => "CRYPTOCURRENCY",
        _ => "ALL",
    }
}

pub async fn search(
    schema: &FinanceSchema,
    query: String,
    lang: Option<String>,
    fields: Option<String>,
    limit: Option<u32>,
    cursor: Option<String>,
) -> Result<CallToolResult, McpError> {
    let field_list = parse_fields(fields);
    let quotes_item_selection = SEARCH_RESULTS_COMPOSITE_FIELDS
        .iter()
        .find(|(name, _)| *name == "quotes")
        .map(|(_, sel)| *sel)
        .unwrap_or("{ symbol }");
    let fields_csv = field_list.as_ref().map(|fs| fs.join(","));
    let page_size = limit.unwrap_or(DEFAULT_MCP_PAGE_SIZE);
    let selection = build_paginated_composite_selection(
        fields_csv.as_deref(),
        GQL_SEARCH_RESULTS_VALID_FIELDS,
        GQL_SEARCH_RESULTS_DEFAULT_FIELDS,
        SEARCH_RESULTS_COMPOSITE_FIELDS,
        "quotes",
        quotes_item_selection,
        Some(page_size),
        cursor.as_deref(),
    );
    let lang_arg = match crate::lang::normalize(lang.as_deref()) {
        Some(l) => format!(", lang: \"{}\"", l),
        None => String::new(),
    };
    let gql_query = format!(
        "query {{ search(query: \"{}\", {}{lang_arg}) {selection} }}",
        crate::tools::gql::escape_gql_string(&query),
        search_counts(page_size)
    );
    let json = execute_query(schema, &gql_query, async_graphql::Variables::default()).await?;
    let data = wrap_nested_connection(unwrap_field(json, "search"), "quotes");
    Ok(CallToolResult::success(vec![
        rmcp::model::ContentBlock::text(serde_json::to_string(&data).map_err(ser_err)?),
    ]))
}

/// Ask for every result the server allows, so pages walk the full quote list,
/// and for one page of news.
fn search_counts(page_size: u32) -> String {
    format!(
        "quotes: {MAX_SEARCH_RESULTS}, news: {}",
        page_size.min(MAX_SEARCH_RESULTS)
    )
}

pub async fn screener(
    schema: &FinanceSchema,
    screener: Screener,
    count: Option<u32>,
    offset: Option<u32>,
    fields: Option<String>,
) -> Result<CallToolResult, McpError> {
    let gql_type = screener.as_scr_id().to_uppercase();
    let n = count.unwrap_or(25);
    let start = offset.unwrap_or(0);
    let field_list = parse_fields(fields);
    let selection = build_type_spec_selection(
        field_list.as_deref(),
        GQL_SCREENER_RESULTS_VALID_FIELDS,
        GQL_SCREENER_RESULTS_DEFAULT_FIELDS,
        SCREENER_RESULTS_COMPOSITE_FIELDS,
    );
    let query = format!(
        "query {{ screener(screener: {gql_type}, count: {n}, offset: {start}) {selection} }}"
    );
    let json = execute_query(schema, &query, async_graphql::Variables::default()).await?;
    let data = unwrap_field(json, "screener");
    Ok(CallToolResult::success(vec![
        rmcp::model::ContentBlock::text(serde_json::to_string(&data).map_err(ser_err)?),
    ]))
}

pub async fn custom_screener(
    schema: &FinanceSchema,
    p: crate::tools::CustomScreenerParams,
) -> Result<CallToolResult, McpError> {
    let variables = async_graphql::Variables::from_json(json!({
        "input": {
            "quoteType": services::screener::gql_quote_type(p.quote_type),
            "size": p.size,
            "offset": p.offset,
            "sort": services::screener::gql_sort(p.sort),
            "columns": p.columns,
            "filter": p.filter,
        }
    }));
    let field_list = parse_fields(p.fields);
    let selection = build_type_spec_selection(
        field_list.as_deref(),
        GQL_CUSTOM_SCREENER_VALID_FIELDS,
        GQL_CUSTOM_SCREENER_DEFAULT_FIELDS,
        CUSTOM_SCREENER_COMPOSITE_FIELDS,
    );
    let query = format!(
        "query($input: GqlCustomScreenerInput!) {{ customScreener(input: $input) {selection} }}"
    );
    let json = execute_query(schema, &query, variables).await?;
    let data: Value = unwrap_field(json, "customScreener");
    Ok(CallToolResult::success(vec![
        rmcp::model::ContentBlock::text(serde_json::to_string(&data).map_err(ser_err)?),
    ]))
}

pub async fn screener_fields(
    schema: &FinanceSchema,
    quote_type: Option<String>,
) -> Result<CallToolResult, McpError> {
    let quote_type = services::screener::gql_quote_type(quote_type);
    let query = "query($quoteType: GqlScreenerQuoteType) { screenerFields(quoteType: $quoteType) { quoteType maxSize fields { name kind description unit operators values } } }";
    let variables = async_graphql::Variables::from_json(json!({ "quoteType": quote_type }));
    let json = execute_query(schema, query, variables).await?;
    let data = unwrap_field(json, "screenerFields");
    Ok(CallToolResult::success(vec![
        rmcp::model::ContentBlock::text(serde_json::to_string(&data).map_err(ser_err)?),
    ]))
}

pub async fn get_lookup(
    schema: &FinanceSchema,
    query: String,
    query_type: Option<LookupType>,
    lang: Option<String>,
    fields: Option<String>,
    logo: Option<bool>,
) -> Result<CallToolResult, McpError> {
    let field_list = parse_fields(fields);
    let selection = build_type_spec_selection(
        field_list.as_deref(),
        GQL_LOOKUP_RESULTS_VALID_FIELDS,
        GQL_LOOKUP_RESULTS_DEFAULT_FIELDS,
        LOOKUP_RESULTS_COMPOSITE_FIELDS,
    );
    let gql_type = lookup_type_to_gql(query_type.unwrap_or(LookupType::All));
    let lang_arg = match crate::lang::normalize(lang.as_deref()) {
        Some(l) => format!(", lang: \"{}\"", l),
        None => String::new(),
    };
    let logo_arg = if logo.unwrap_or(false) {
        ", logo: true".to_string()
    } else {
        String::new()
    };
    let gql_query = format!(
        "query {{ lookup(query: \"{}\", type: {gql_type}{lang_arg}{logo_arg}) {selection} }}",
        crate::tools::gql::escape_gql_string(&query)
    );
    let json = execute_query(schema, &gql_query, async_graphql::Variables::default()).await?;
    let data = unwrap_field(json, "lookup");
    Ok(CallToolResult::success(vec![
        rmcp::model::ContentBlock::text(serde_json::to_string(&data).map_err(ser_err)?),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_asks_for_all_quotes_and_a_page_of_news() {
        assert_eq!(search_counts(25), "quotes: 100, news: 25");
        assert_eq!(search_counts(500), "quotes: 100, news: 100");
    }

    #[test]
    fn lookup_type_to_gql_maps_every_variant() {
        assert_eq!(lookup_type_to_gql(LookupType::All), "ALL");
        assert_eq!(lookup_type_to_gql(LookupType::Equity), "EQUITY");
        assert_eq!(lookup_type_to_gql(LookupType::MutualFund), "MUTUAL_FUND");
        assert_eq!(lookup_type_to_gql(LookupType::Etf), "ETF");
        assert_eq!(lookup_type_to_gql(LookupType::Index), "INDEX");
        assert_eq!(lookup_type_to_gql(LookupType::Future), "FUTURE");
        assert_eq!(lookup_type_to_gql(LookupType::Currency), "CURRENCY");
        assert_eq!(
            lookup_type_to_gql(LookupType::Cryptocurrency),
            "CRYPTOCURRENCY"
        );
    }
}

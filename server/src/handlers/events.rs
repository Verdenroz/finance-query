use async_graphql::{Name, Variables};
use axum::{
    extract::{Extension, Path, Query},
    http::StatusCode,
    response::{IntoResponse, Json},
};
use finance_query_server::graphql::{
    self,
    fields::{
        DIVIDENDS_COMPOSITE_FIELDS, GQL_DIVIDENDS_VALID_FIELDS, GQL_SPLIT_VALID_FIELDS,
        gql_string_list_literal, unwrap_field, unwrap_ticker_field,
    },
    pagination::{
        build_connection_selection, build_paginated_composite_selection, unwrap_nested_connection,
    },
};
use finance_query_server::params::{
    BatchCapitalGainsQuery, BatchDividendsQuery, BatchSplitsQuery, DividendsQuery, RangeQuery,
};
use tracing::info;

use super::gql_bridge::{build_rest_selection, execute_gql_rest, gql_literal};

///
/// Query: `range` (str, default "max")
pub(crate) async fn get_dividends(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Path(symbol): Path<String>,
    Query(params): Query<DividendsQuery>,
) -> impl IntoResponse {
    let gql_range = gql_literal!(time_range, params.range);
    let dividends_item_selection = DIVIDENDS_COMPOSITE_FIELDS
        .iter()
        .find(|(name, _)| *name == "dividends")
        .map(|(_, sel)| *sel)
        .unwrap_or("{ timestamp amount }");
    let selection = build_paginated_composite_selection(
        params.fields.as_deref(),
        GQL_DIVIDENDS_VALID_FIELDS,
        GQL_DIVIDENDS_VALID_FIELDS,
        DIVIDENDS_COMPOSITE_FIELDS,
        "dividends",
        dividends_item_selection,
        params.limit,
        params.cursor.as_deref(),
    );
    let query = format!(
        "query GetDivs($symbol: String!) {{ ticker(symbol: $symbol) {{ dividends(range: {gql_range}) {selection} }} }}"
    );
    info!(
        "Fetching dividends for {} (range={:?})",
        symbol, params.range
    );

    let mut vars = Variables::default();
    vars.insert(Name::new("symbol"), symbol.clone().into());
    let data = match execute_gql_rest(&schema, &query, vars).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };
    let paginated = params.limit.is_some() || params.cursor.is_some();
    let result = unwrap_nested_connection(
        unwrap_ticker_field(data, "dividends"),
        "dividends",
        paginated,
    );
    (StatusCode::OK, Json(result)).into_response()
}

/// GET /v2/splits/{symbol}
pub(crate) async fn get_splits(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Path(symbol): Path<String>,
    Query(params): Query<RangeQuery>,
) -> impl IntoResponse {
    let gql_range = gql_literal!(time_range, params.range);
    let selection = build_rest_selection(params.fields.as_deref(), GQL_SPLIT_VALID_FIELDS);
    let query = format!(
        "query GetSplits($symbol: String!) {{ ticker(symbol: $symbol) {{ splits(range: {gql_range}) {selection} }} }}"
    );
    info!("Fetching splits for {} (range={:?})", symbol, params.range);

    let mut vars = Variables::default();
    vars.insert(Name::new("symbol"), symbol.clone().into());
    let data = match execute_gql_rest(&schema, &query, vars).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };
    (StatusCode::OK, Json(unwrap_ticker_field(data, "splits"))).into_response()
}

/// GET /v2/capital-gains/{symbol}
pub(crate) async fn get_capital_gains(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Path(symbol): Path<String>,
    Query(params): Query<RangeQuery>,
) -> impl IntoResponse {
    let gql_range = gql_literal!(time_range, params.range);
    let selection = build_rest_selection(params.fields.as_deref(), &["timestamp", "amount"]);
    let query = format!(
        "query GetCG($symbol: String!) {{ ticker(symbol: $symbol) {{ capitalGains(range: {gql_range}) {selection} }} }}"
    );
    info!(
        "Fetching capital gains for {} (range={:?})",
        symbol, params.range
    );

    let mut vars = Variables::default();
    vars.insert(Name::new("symbol"), symbol.clone().into());
    let data = match execute_gql_rest(&schema, &query, vars).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };
    (
        StatusCode::OK,
        Json(unwrap_ticker_field(data, "capitalGains")),
    )
        .into_response()
}

/// GET /v2/dividends?symbols=<csv>&range=<str>
pub(crate) async fn get_batch_dividends(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Query(params): Query<BatchDividendsQuery>,
) -> impl IntoResponse {
    let symbols: Vec<&str> = params.symbols.split(',').map(|s| s.trim()).collect();
    let gql_range = gql_literal!(time_range, params.range);
    let selection =
        build_connection_selection(batch_dividends_item_selection(params.fields.as_deref()));
    let syms_literal = finance_query_server::graphql::fields::gql_string_list_literal(&symbols);

    let mut conn_args = Vec::new();
    if let Some(limit) = params.limit {
        conn_args.push(format!("first: {limit}"));
    }
    if let Some(cursor) = params.cursor.as_deref() {
        conn_args.push(format!(
            "after: \"{}\"",
            cursor.replace('\\', "\\\\").replace('"', "\\\"")
        ));
    }
    let conn_args_str = if conn_args.is_empty() {
        String::new()
    } else {
        format!("({})", conn_args.join(", "))
    };

    let query = format!(
        "query {{ dividendsBatch(symbols: [{}], range: {}) {{ dividends{} {} errors {{ symbol message }} }} }}",
        syms_literal, gql_range, conn_args_str, selection
    );
    info!(
        "Fetching batch dividends for {} symbols (range={})",
        symbols.len(),
        params.range
    );

    let data = match execute_gql_rest(&schema, &query, Variables::default()).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };
    let paginated = params.limit.is_some() || params.cursor.is_some();
    let result =
        unwrap_nested_connection(unwrap_field(data, "dividendsBatch"), "dividends", paginated);
    (StatusCode::OK, Json(result)).into_response()
}

/// GET /v2/splits?symbols=<csv>&range=<str>
pub(crate) async fn get_batch_splits(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Query(params): Query<BatchSplitsQuery>,
) -> impl IntoResponse {
    let symbols: Vec<&str> = params.symbols.split(',').map(|s| s.trim()).collect();
    let gql_range = gql_literal!(time_range, params.range);
    let syms_literal = gql_string_list_literal(&symbols);
    let item_selection = build_rest_selection(params.fields.as_deref(), GQL_SPLIT_VALID_FIELDS);

    let query = format!(
        "query {{ splitsBatch(symbols: [{}], range: {}) {{ splits {{ symbol splits {} }} errors {{ symbol message }} }} }}",
        syms_literal, gql_range, item_selection
    );

    info!(
        "Fetching batch splits for {} symbols (range={})",
        symbols.len(),
        params.range
    );

    let data = match execute_gql_rest(&schema, &query, Variables::default()).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };
    (StatusCode::OK, Json(unwrap_field(data, "splitsBatch"))).into_response()
}

/// GET /v2/capital-gains?symbols=<csv>&range=<str>
pub(crate) async fn get_batch_capital_gains(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Query(params): Query<BatchCapitalGainsQuery>,
) -> impl IntoResponse {
    let symbols: Vec<&str> = params.symbols.split(',').map(|s| s.trim()).collect();
    let gql_range = gql_literal!(time_range, params.range);
    let syms_literal = gql_string_list_literal(&symbols);
    let item_selection = build_rest_selection(params.fields.as_deref(), &["timestamp", "amount"]);

    let query = format!(
        "query {{ capitalGainsBatch(symbols: [{}], range: {}) {{ capitalGains {{ symbol capitalGains {} }} errors {{ symbol message }} }} }}",
        syms_literal, gql_range, item_selection
    );

    info!(
        "Fetching batch capital gains for {} symbols (range={})",
        symbols.len(),
        params.range
    );

    let data = match execute_gql_rest(&schema, &query, Variables::default()).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };
    (
        StatusCode::OK,
        Json(unwrap_field(data, "capitalGainsBatch")),
    )
        .into_response()
}

/// One batch dividends node. Only `fields=symbol` leaves the dividends out.
fn batch_dividends_item_selection(fields: Option<&str>) -> &'static str {
    let want_dividends = fields
        .map(|f| f.split(',').any(|x| x.trim() != "symbol"))
        .unwrap_or(true);
    if want_dividends {
        "{ symbol dividends { timestamp amount } }"
    } else {
        "{ symbol }"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_fields_naming_dividend_fields_keep_the_dividends() {
        assert_eq!(
            batch_dividends_item_selection(Some("amount")),
            "{ symbol dividends { timestamp amount } }"
        );
        assert_eq!(batch_dividends_item_selection(Some("symbol")), "{ symbol }");
    }
}

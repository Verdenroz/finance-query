use async_graphql::{Name, Variables};
use axum::{
    extract::{Extension, Path, Query},
    http::StatusCode,
    response::{IntoResponse, Json},
};
use finance_query_server::graphql::{
    self,
    fields::{
        GQL_INDICATORS_VALID_FIELDS, INDICATOR_COMPOSITE_FIELDS, gql_string_list_literal,
        unwrap_field, unwrap_ticker_field,
    },
    pagination::{build_connection_selection, unwrap_nested_connection},
};
use finance_query_server::params::{BatchIndicatorsQuery, IndicatorsQuery};
use tracing::info;

use super::gql_bridge::{build_rest_composite_selection, execute_gql_rest, gql_literal};

/// GET /v2/indicators/{symbol}
pub(crate) async fn get_indicators(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Path(symbol): Path<String>,
    Query(params): Query<IndicatorsQuery>,
) -> impl IntoResponse {
    let gql_interval = gql_literal!(interval, params.interval);
    let gql_range = gql_literal!(time_range, params.range);
    let selection = build_rest_indicators_selection(params.fields.as_deref());
    let query = format!(
        "query GetIndicators($symbol: String!) {{ ticker(symbol: $symbol) {{ indicators(interval: {gql_interval}, range: {gql_range}) {selection} }} }}"
    );
    info!(
        "Calculating indicators for {} with interval={}, range={}",
        symbol, params.interval, params.range
    );
    let mut vars = Variables::default();
    vars.insert(Name::new("symbol"), symbol.clone().into());
    let data = match execute_gql_rest(&schema, &query, vars).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };
    (
        StatusCode::OK,
        Json(unwrap_ticker_field(data, "indicators")),
    )
        .into_response()
}

/// GET /v2/indicators?symbols=<csv>&interval=<str>&range=<str>
pub(crate) async fn get_batch_indicators(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Query(params): Query<BatchIndicatorsQuery>,
) -> impl IntoResponse {
    let gql_interval = gql_literal!(interval, params.interval);
    let gql_range = gql_literal!(time_range, params.range);
    let syms: Vec<&str> = params.symbols.split(',').map(|s| s.trim()).collect();
    let syms_literal = gql_string_list_literal(&syms);
    let item_selection = batch_indicators_item_selection(params.fields.as_deref());
    let selection = build_connection_selection(&item_selection);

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
        "query {{ indicatorsBatch(symbols: [{}], interval: {gql_interval}, range: {gql_range}) {{ indicators{} {} errors {{ symbol message }} }} }}",
        syms_literal, conn_args_str, selection
    );
    info!(
        "Fetching batch indicators for {} symbols (interval={}, range={})",
        syms.len(),
        params.interval,
        params.range
    );
    let data = match execute_gql_rest(&schema, &query, Variables::default()).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };
    let paginated = params.limit.is_some() || params.cursor.is_some();
    let result = unwrap_nested_connection(
        unwrap_field(data, "indicatorsBatch"),
        "indicators",
        paginated,
    );
    (StatusCode::OK, Json(result)).into_response()
}

/// One `indicators` node. Only `fields=symbol` leaves the indicators out; other
/// names choose among the indicators' own fields.
fn batch_indicators_item_selection(fields: Option<&str>) -> String {
    // Top-level batch wrapper fields are "symbol"/"indicators" (GqlSymbolIndicators);
    // "indicators" is itself composite and needs its own nested sub-selection.
    let want_indicators = fields
        .map(|f| f.split(',').any(|x| x.trim() != "symbol"))
        .unwrap_or(true);
    if !want_indicators {
        return "{ symbol }".to_string();
    }
    format!(
        "{{ symbol indicators {} }}",
        build_rest_indicators_selection(fields)
    )
}

/// Build the `indicators { ... }` selection set, expanding any composite
/// field (stochastic, macd, aroon, ...) with its required nested
/// sub-selection. Mirrors `build_indicators_selection` in
/// mcp/src/tools/gql.rs.
fn build_rest_indicators_selection(fields: Option<&str>) -> String {
    build_rest_composite_selection(
        fields,
        GQL_INDICATORS_VALID_FIELDS,
        INDICATOR_COMPOSITE_FIELDS,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_fields_naming_indicators_keep_them() {
        assert_eq!(
            batch_indicators_item_selection(Some("sma20")),
            "{ symbol indicators { sma20 } }"
        );
        assert_eq!(
            batch_indicators_item_selection(Some("symbol")),
            "{ symbol }"
        );
    }
}

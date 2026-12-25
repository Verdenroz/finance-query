use async_graphql::Variables;
use axum::{
    extract::{Extension, Path, Query},
    http::StatusCode,
    response::{IntoResponse, Json},
};
use finance_query_server::graphql::{
    self,
    fields::{
        GQL_CANDLE_VALID_FIELDS, GQL_CHART_META_VALID_FIELDS, GQL_CHART_VALID_FIELDS,
        GQL_SPARK_VALID_FIELDS, escape_gql_string, gql_string_list_literal, unwrap_field,
        unwrap_ticker_field,
    },
    pagination::{
        build_connection_selection, connection_nodes, connection_page_info,
        unwrap_nested_connection,
    },
};
use finance_query_server::params::{BatchChartsQuery, ChartQuery, SparkQuery};
use tracing::info;

use super::gql_bridge::{build_rest_selection, execute_gql_rest, gql_literal};

///
/// Query: `interval` (default 1d), `range` (default 1mo), `start` (opt i64),
/// `end` (opt i64), `events` (bool), `patterns` (bool), `fields` (csv)
pub(crate) async fn get_chart(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Path(symbol): Path<String>,
    Query(params): Query<ChartQuery>,
) -> impl IntoResponse {
    let selection = with_chart_extras(
        build_rest_chart_selection(
            params.fields.as_deref(),
            params.limit,
            params.cursor.as_deref(),
        ),
        params.events,
        params.patterns,
    );

    if params.start.is_none() && params.end.is_some() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": "`end` requires `start` to be set", "status": 400})),
        )
            .into_response();
    }

    let gql_interval = gql_literal!(interval, params.interval);
    let gql_range = gql_literal!(time_range, params.range);
    let window = chart_window(gql_interval, gql_range, params.start, params.end);
    let events_arg = if params.events { ", events: true" } else { "" };
    let patterns_arg = if params.patterns {
        ", patterns: true"
    } else {
        ""
    };
    let query = format!(
        "query GetChart($symbol: String!) {{ ticker(symbol: $symbol) {{ chart({window}{events_arg}{patterns_arg}) {selection} }} }}"
    );

    info!(
        "Fetching chart data for {} (events={}, patterns={}, fields={:?})",
        symbol, params.events, params.patterns, params.fields
    );

    let mut vars = Variables::default();
    vars.insert(async_graphql::Name::new("symbol"), symbol.clone().into());

    let data = match execute_gql_rest(&schema, &query, vars).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };
    let paginated = params.limit.is_some() || params.cursor.is_some();
    let result = unwrap_nested_connection(unwrap_ticker_field(data, "chart"), "candles", paginated);
    (StatusCode::OK, Json(result)).into_response()
}

/// The `chart` arguments choosing candles: `interval` with either an explicit
/// `start`/`end` window (`end` defaulting to now) or a `range`.
fn chart_window(interval: &str, range: &str, start: Option<i64>, end: Option<i64>) -> String {
    match start {
        Some(start) => {
            let end = end.unwrap_or_else(|| {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs() as i64
            });
            format!("interval: {interval}, start: {start}, end: {end}")
        }
        None => format!("interval: {interval}, range: {range}"),
    }
}

/// GET /v2/charts?symbols=<csv>&interval=<str>&range=<str>&patterns=<bool>
pub(crate) async fn get_batch_charts(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Query(params): Query<BatchChartsQuery>,
) -> impl IntoResponse {
    let symbols: Vec<&str> = params.symbols.split(',').map(|s| s.trim()).collect();
    let gql_interval = gql_literal!(interval, params.interval);
    let gql_range = gql_literal!(time_range, params.range);
    let patterns_arg = if params.patterns {
        ", patterns: true"
    } else {
        ""
    };

    let item_selection = batch_chart_item_selection(params.fields.as_deref(), params.patterns);
    let selection = build_connection_selection(&item_selection);
    let syms_literal = gql_string_list_literal(&symbols);

    let mut conn_args = Vec::new();
    if let Some(limit) = params.limit {
        conn_args.push(format!("first: {limit}"));
    }
    if let Some(cursor) = params.cursor.as_deref() {
        conn_args.push(format!("after: \"{}\"", escape_gql_string(cursor)));
    }
    let conn_args_str = if conn_args.is_empty() {
        String::new()
    } else {
        format!("({})", conn_args.join(", "))
    };

    let query = format!(
        "query {{ charts(symbols: [{}], interval: {}, range: {}{}) {{ charts{} {} errors {{ symbol message }} }} }}",
        syms_literal, gql_interval, gql_range, patterns_arg, conn_args_str, selection
    );

    info!(
        "Fetching batch charts for {} symbols (interval={}, range={}, patterns={})",
        symbols.len(),
        params.interval,
        params.range,
        params.patterns
    );

    let data = match execute_gql_rest(&schema, &query, Variables::default()).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };
    let mut outer = unwrap_field(data, "charts");
    let charts_conn = outer
        .as_object_mut()
        .and_then(|obj| obj.get("charts").cloned())
        .unwrap_or(serde_json::Value::Null);
    let mut nodes = connection_nodes(&charts_conn);
    for item in nodes.iter_mut() {
        if let Some(chart) = item.get("chart").cloned() {
            item["chart"] = unwrap_nested_connection(chart, "candles", false);
        }
    }
    let paginated = params.limit.is_some() || params.cursor.is_some();
    let charts_value = if paginated {
        serde_json::json!({ "items": nodes, "pageInfo": connection_page_info(&charts_conn) })
    } else {
        serde_json::Value::Array(nodes)
    };
    if let Some(obj) = outer.as_object_mut() {
        obj.insert("charts".to_string(), charts_value);
    }
    (StatusCode::OK, Json(outer)).into_response()
}

/// One `charts` node. Only `fields=symbol` leaves the chart out; other names
/// choose among the chart's own fields.
fn batch_chart_item_selection(fields: Option<&str>, patterns: bool) -> String {
    // Top-level batch wrapper fields are "symbol"/"chart" (GqlSymbolChart);
    // "chart" is itself composite and needs its own nested sub-selection.
    let want_chart = fields
        .map(|f| f.split(',').any(|x| x.trim() != "symbol"))
        .unwrap_or(true);
    if !want_chart {
        return "{ symbol }".to_string();
    }
    format!(
        "{{ symbol chart {} }}",
        with_chart_extras(
            build_rest_chart_selection(fields, None, None),
            false,
            patterns
        )
    )
}

/// GET /v2/spark
///
/// Batch fetch sparkline data for multiple symbols in a single request.
/// Optimized for rendering sparkline charts with only close prices.
///
/// Query: `symbols` (comma-separated, required), `interval` (default "1d"), `range` (default "1mo")
pub(crate) async fn get_spark(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Query(params): Query<SparkQuery>,
) -> impl IntoResponse {
    let symbols: Vec<&str> = params.symbols.split(',').map(|s| s.trim()).collect();
    let gql_interval = gql_literal!(interval, params.interval);
    let gql_range = gql_literal!(time_range, params.range);
    let syms_literal = gql_string_list_literal(&symbols);
    let item_selection = build_rest_spark_selection(params.fields.as_deref());

    let query = format!(
        "query {{ spark(symbols: [{}], interval: {}, range: {}) {{ sparks {} errors {{ symbol message }} }} }}",
        syms_literal, gql_interval, gql_range, item_selection
    );

    info!(
        "Fetching spark data for {} symbols (interval={}, range={})",
        symbols.len(),
        params.interval,
        params.range
    );

    let data = match execute_gql_rest(&schema, &query, Variables::default()).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };
    (StatusCode::OK, Json(unwrap_field(data, "spark"))).into_response()
}

/// Build the `spark { ... }` per-item selection set, expanding `meta` with its
/// required nested sub-selection. Mirrors `build_rest_chart_selection`.
fn build_rest_spark_selection(fields: Option<&str>) -> String {
    let top_selection = build_rest_selection(fields, GQL_SPARK_VALID_FIELDS);
    if !top_selection.contains("meta") {
        return top_selection;
    }
    let mut sel = String::from("{ ");
    for f in ["symbol", "timestamps", "closes", "interval", "range"] {
        if top_selection.contains(f) {
            sel.push_str(f);
            sel.push(' ');
        }
    }
    sel.push_str("meta ");
    sel.push_str(&build_rest_selection(None, GQL_CHART_META_VALID_FIELDS));
    sel.push_str(" }");
    sel
}

/// Build the `chart { ... }` (or nested `charts.chart { ... }`) selection
/// set, expanding `meta`/`candles` with their required nested sub-selection.
/// Mirrors `build_chart_selection` in mcp/src/tools/chart.rs.
/// `candles` is a paginated Connection field; `limit`/`cursor` are `None` for
/// batch callers (which don't expose pagination params for the nested list).
pub(crate) fn build_rest_chart_selection(
    fields: Option<&str>,
    limit: Option<u32>,
    cursor: Option<&str>,
) -> String {
    let top_selection = build_rest_selection(fields, GQL_CHART_VALID_FIELDS);
    let want_meta = top_selection.contains("meta");
    let want_candles = top_selection.contains("candles");
    if !want_meta && !want_candles {
        return top_selection;
    }
    let mut sel = String::from("{ ");
    for f in ["symbol", "interval", "range"] {
        if top_selection.contains(f) {
            sel.push_str(f);
            sel.push(' ');
        }
    }
    if want_meta {
        sel.push_str("meta ");
        sel.push_str(&build_rest_selection(None, GQL_CHART_META_VALID_FIELDS));
        sel.push(' ');
    }
    if want_candles {
        let mut args = Vec::new();
        if let Some(limit) = limit {
            args.push(format!("first: {limit}"));
        }
        if let Some(cursor) = cursor {
            args.push(format!("after: \"{}\"", escape_gql_string(cursor)));
        }
        sel.push_str("candles");
        if !args.is_empty() {
            sel.push('(');
            sel.push_str(&args.join(", "));
            sel.push(')');
        }
        sel.push(' ');
        sel.push_str(&build_connection_selection(&build_rest_selection(
            None,
            GQL_CANDLE_VALID_FIELDS,
        )));
        sel.push(' ');
    }
    sel.push('}');
    sel
}

/// Add the fields a chart's `events` and `patterns` flags fill to `selection`,
/// so a REST response carries what its flags asked for and nothing else.
fn with_chart_extras(mut selection: String, events: bool, patterns: bool) -> String {
    let mut extras = String::new();
    if patterns {
        extras.push_str("patterns ");
    }
    if events {
        extras.push_str(
            "dividends { timestamp amount } splits { timestamp numerator denominator ratio } capitalGains { timestamp amount } ",
        );
    }
    if !extras.is_empty() && selection.ends_with('}') {
        selection.pop();
        selection.push_str(&extras);
        selection.push('}');
    }
    selection
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chart_flags_add_only_the_fields_they_fill() {
        let base = build_rest_chart_selection(Some("symbol"), None, None);
        assert_eq!(with_chart_extras(base.clone(), false, false), base);
        let patterns = with_chart_extras(base.clone(), false, true);
        assert!(patterns.contains("patterns") && !patterns.contains("dividends"));
        let events = with_chart_extras(base, true, false);
        assert!(events.contains("dividends {") && events.contains("capitalGains {"));
        assert!(!events.contains("patterns"));
        assert!(events.ends_with('}'));
    }

    #[test]
    fn batch_fields_naming_chart_fields_keep_the_chart() {
        let candles = batch_chart_item_selection(Some("candles"), false);
        assert!(candles.contains("chart { candles"), "{candles}");
        assert!(!candles.contains("meta"), "{candles}");
        assert_eq!(
            batch_chart_item_selection(Some("symbol"), false),
            "{ symbol }"
        );
    }

    #[test]
    fn an_explicit_window_keeps_the_interval() {
        let window = chart_window(
            "ONE_HOUR",
            "ONE_MONTH",
            Some(1_700_000_000),
            Some(1_700_086_400),
        );
        assert_eq!(
            window,
            "interval: ONE_HOUR, start: 1700000000, end: 1700086400"
        );
    }

    #[test]
    fn a_range_window_keeps_the_interval() {
        assert_eq!(
            chart_window("ONE_HOUR", "ONE_MONTH", None, None),
            "interval: ONE_HOUR, range: ONE_MONTH"
        );
    }
}

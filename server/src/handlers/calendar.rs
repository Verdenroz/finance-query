use async_graphql::Variables;
use axum::{
    extract::{Extension, Query},
    http::StatusCode,
    response::{IntoResponse, Json},
};
use finance_query_server::graphql::{
    self,
    fields::{
        CALENDAR_EVENT_UNION_SELECTION, GQL_CALENDAR_VALID_FIELDS, gql_string_list_literal,
        unwrap_field,
    },
};
use finance_query_server::params::CalendarQuery;
use tracing::info;

use super::gql_bridge::{build_rest_union_selection, execute_gql_rest, gql_literal};

/// Build the `calendar { ... }` selection set, expanding `event` with its
/// full union inline-fragment selection (see `CALENDAR_EVENT_UNION_SELECTION`).
fn build_rest_calendar_selection(fields: Option<&str>) -> String {
    build_rest_union_selection(
        fields,
        GQL_CALENDAR_VALID_FIELDS,
        "event",
        &["timestamp", "date", "symbol"],
        CALENDAR_EVENT_UNION_SELECTION,
    )
}

/// GET /v2/calendar?symbols=<csv>&range=<str>
pub(crate) async fn get_calendar(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Query(params): Query<CalendarQuery>,
) -> impl IntoResponse {
    let symbols: Vec<&str> = params.symbols.split(',').map(|s| s.trim()).collect();
    let syms_literal = gql_string_list_literal(&symbols);
    let gql_range = gql_literal!(time_range, params.range);
    let selection = build_rest_calendar_selection(params.fields.as_deref());

    let query = format!(
        "query {{ calendar(symbols: [{}], range: {}) {} }}",
        syms_literal, gql_range, selection
    );

    info!(
        "Fetching calendar for {} symbols (range={})",
        symbols.len(),
        params.range
    );

    let data = match execute_gql_rest(&schema, &query, Variables::default()).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };
    (StatusCode::OK, Json(unwrap_field(data, "calendar"))).into_response()
}

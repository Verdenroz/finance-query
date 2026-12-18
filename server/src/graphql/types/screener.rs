//! GraphQL types for predefined and custom stock/fund screeners and the field listing.
//!
//! `ScreenerQuote`'s `FormattedValue<T>` fields follow the same convention as
//! `GqlQuote`: the resolver runs `ValueFormat::transform()` on the raw JSON
//! first, so these are exposed as opaque `Json<GqlFormattedValue>` here
//! (scalar in raw mode, string in fmt mode, full object in both mode).

use super::enums::{GqlScreenerFieldKind, GqlScreenerQuoteType, GqlSortOrder};
use super::formatted::GqlFormattedValue;
use async_graphql::{InputObject, Json, SimpleObject};
use serde::Deserialize;

/// A single quote result from a predefined or custom screener.
#[derive(SimpleObject, Deserialize, Debug, Clone, Default)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase", default)]
pub struct GqlScreenerQuote {
    pub symbol: String,
    pub short_name: Option<String>,
    pub long_name: Option<String>,
    pub display_name: Option<String>,
    pub quote_type: String,
    pub exchange: Option<String>,
    pub regular_market_price: Json<GqlFormattedValue>,
    pub regular_market_change: Json<GqlFormattedValue>,
    pub regular_market_change_percent: Json<GqlFormattedValue>,
    pub regular_market_open: Option<Json<GqlFormattedValue>>,
    pub regular_market_day_high: Option<Json<GqlFormattedValue>>,
    pub regular_market_day_low: Option<Json<GqlFormattedValue>>,
    pub regular_market_previous_close: Option<Json<GqlFormattedValue>>,
    pub regular_market_time: Option<Json<GqlFormattedValue>>,
    pub regular_market_volume: Option<Json<GqlFormattedValue>>,
    #[graphql(name = "averageDailyVolume3m")]
    pub average_daily_volume_3m: Option<Json<GqlFormattedValue>>,
    #[graphql(name = "averageDailyVolume10d")]
    pub average_daily_volume_10d: Option<Json<GqlFormattedValue>>,
    pub market_cap: Option<Json<GqlFormattedValue>>,
    pub shares_outstanding: Option<Json<GqlFormattedValue>>,
    pub fifty_two_week_high: Option<Json<GqlFormattedValue>>,
    pub fifty_two_week_low: Option<Json<GqlFormattedValue>>,
    pub fifty_two_week_change: Option<Json<GqlFormattedValue>>,
    pub fifty_two_week_change_percent: Option<Json<GqlFormattedValue>>,
    pub fifty_day_average: Option<Json<GqlFormattedValue>>,
    pub fifty_day_average_change: Option<Json<GqlFormattedValue>>,
    pub fifty_day_average_change_percent: Option<Json<GqlFormattedValue>>,
    pub two_hundred_day_average: Option<Json<GqlFormattedValue>>,
    pub two_hundred_day_average_change: Option<Json<GqlFormattedValue>>,
    pub two_hundred_day_average_change_percent: Option<Json<GqlFormattedValue>>,
    pub average_analyst_rating: Option<String>,
    #[graphql(name = "trailingPE")]
    #[serde(rename = "trailingPE")]
    pub trailing_pe: Option<Json<GqlFormattedValue>>,
    #[graphql(name = "forwardPE")]
    #[serde(rename = "forwardPE")]
    pub forward_pe: Option<Json<GqlFormattedValue>>,
    pub price_to_book: Option<Json<GqlFormattedValue>>,
    pub book_value: Option<Json<GqlFormattedValue>>,
    pub eps_trailing_twelve_months: Option<Json<GqlFormattedValue>>,
    pub eps_forward: Option<Json<GqlFormattedValue>>,
    pub eps_current_year: Option<Json<GqlFormattedValue>>,
    pub price_eps_current_year: Option<Json<GqlFormattedValue>>,
    pub dividend_yield: Option<Json<GqlFormattedValue>>,
    pub dividend_rate: Option<Json<GqlFormattedValue>>,
    pub dividend_date: Option<Json<GqlFormattedValue>>,
    pub trailing_annual_dividend_rate: Option<Json<GqlFormattedValue>>,
    pub trailing_annual_dividend_yield: Option<Json<GqlFormattedValue>>,
    pub bid: Option<Json<GqlFormattedValue>>,
    pub bid_size: Option<Json<GqlFormattedValue>>,
    pub ask: Option<Json<GqlFormattedValue>>,
    pub ask_size: Option<Json<GqlFormattedValue>>,
    pub post_market_price: Option<Json<GqlFormattedValue>>,
    pub post_market_change: Option<Json<GqlFormattedValue>>,
    pub post_market_change_percent: Option<Json<GqlFormattedValue>>,
    pub post_market_time: Option<Json<GqlFormattedValue>>,
    pub pre_market_price: Option<Json<GqlFormattedValue>>,
    pub pre_market_change: Option<Json<GqlFormattedValue>>,
    pub pre_market_change_percent: Option<Json<GqlFormattedValue>>,
    pub pre_market_time: Option<Json<GqlFormattedValue>>,
    pub earnings_timestamp: Option<Json<GqlFormattedValue>>,
    pub earnings_timestamp_start: Option<Json<GqlFormattedValue>>,
    pub earnings_timestamp_end: Option<Json<GqlFormattedValue>>,
    pub currency: Option<String>,
}

/// Results from a predefined screener.
#[derive(SimpleObject, Deserialize, Debug, Clone, Default)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase", default)]
pub struct GqlScreenerResults {
    pub quotes: Vec<GqlScreenerQuote>,
    #[graphql(name = "type")]
    #[serde(rename = "type")]
    pub screener_type: String,
    pub description: Option<String>,
    pub last_updated: Option<i64>,
    pub total: Option<i64>,
}

/// One row of a custom screener page.
#[derive(SimpleObject, Deserialize, Debug, Clone, Default)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase", default)]
pub struct GqlScreenerRow {
    /// The row's quote.
    pub quote: GqlScreenerQuote,
    /// Requested `columns`, keyed by field name, each a formatted number.
    pub values: Json<serde_json::Value>,
    /// Category values (sector, exchange) Yahoo returned with the row.
    pub categories: Option<Json<serde_json::Value>>,
}

/// One page of custom screener results.
#[derive(SimpleObject, Deserialize, Debug, Clone, Default)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase", default)]
pub struct GqlCustomScreenerResults {
    pub rows: Vec<GqlScreenerRow>,
    /// Matches across all pages, when Yahoo reports them.
    pub total: Option<i64>,
    pub offset: i64,
    /// Records on this page, including skipped ones.
    #[graphql(name = "size")]
    pub records: i64,
    /// Records dropped because they carried no symbol or failed to decode.
    pub skipped: i64,
}

/// Sorting of a custom screener page.
#[derive(InputObject, Debug, Clone, Default)]
#[graphql(rename_fields = "camelCase")]
pub struct GqlScreenerSort {
    /// Field to sort by (default: the quote type's default field).
    pub field: Option<String>,
    /// Sort order (default: desc).
    pub order: Option<GqlSortOrder>,
}

/// A filter tree and its settings for `customScreener`. Every value is
/// validated by the library; `GET /v2/screeners/fields` lists the valid ones.
#[derive(InputObject, Debug, Clone)]
#[graphql(rename_fields = "camelCase")]
pub struct GqlCustomScreenerInput {
    /// Quote type (default: equity).
    pub quote_type: Option<GqlScreenerQuoteType>,
    /// Number of results (default: 25, max: 250).
    pub size: Option<u32>,
    /// Pagination offset (default: 0).
    pub offset: Option<u32>,
    /// Sort field and order; each defaults to the quote type's default.
    pub sort: Option<GqlScreenerSort>,
    /// Extra fields to return per row in `values`.
    pub columns: Option<Vec<String>>,
    /// Filter tree: `{"and": [...]}`, `{"or": [...]}` or `{"field", "op", "value"}`.
    pub filter: Option<Json<serde_json::Value>>,
}

/// A field a custom screener accepts.
#[derive(SimpleObject, Deserialize, Debug, Clone, Default)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase", default)]
pub struct GqlScreenerField {
    pub name: String,
    pub kind: GqlScreenerFieldKind,
    pub description: String,
    /// Unit of a numeric field.
    pub unit: Option<String>,
    /// Filter operators the field accepts.
    pub operators: Vec<String>,
    /// Allowed values of a categorical field.
    pub values: Vec<String>,
}

/// The fields a custom screener accepts for one quote type.
#[derive(SimpleObject, Deserialize, Debug, Clone, Default)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase", default)]
pub struct GqlScreenerFields {
    pub quote_type: GqlScreenerQuoteType,
    pub fields: Vec<GqlScreenerField>,
    /// Largest accepted page size.
    pub max_size: i64,
}

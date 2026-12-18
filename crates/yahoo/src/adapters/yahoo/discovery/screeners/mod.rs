use crate::adapters::yahoo::client::YahooClient;
use finance_query_base::error::Result;
use finance_query_base::models::discovery::screeners::{
    CustomScreenerResults, EquityField, ScreenerOptions, ScreenerQuery, ScreenerQuote,
    ScreenerResults,
};
use finance_query_types::constants::screeners::Screener;

mod decode;
mod wire;

pub(crate) use decode::decode_predefined;
pub use wire::WireField;
pub(crate) use wire::WireQuery;

/// Fetch data from a predefined Yahoo Finance screener.
///
/// Delegates to [`YahooClient::get_screener`] for the typed result.
pub async fn fetch(
    client: &YahooClient,
    screener: Screener,
    options: &ScreenerOptions,
) -> Result<ScreenerResults> {
    client.get_screener(screener, options).await
}

/// Runs a custom screener query and returns one page of rows.
pub async fn fetch_custom<F: WireField>(
    client: &YahooClient,
    query: &ScreenerQuery<F>,
) -> Result<CustomScreenerResults<F>> {
    let body = client
        .custom_screener_raw(&WireQuery::from_query(query)?)
        .await?;
    decode::decode_page(body, query.get_columns())
}

pub(crate) async fn fetch_wire_page(
    client: &YahooClient,
    query: &WireQuery,
) -> Result<CustomScreenerResults<EquityField>> {
    let body = client.custom_screener_raw(query).await?;
    decode::decode_page::<EquityField>(body, &[])
}

pub(crate) async fn fetch_wire(
    client: &YahooClient,
    query: &WireQuery,
) -> Result<Vec<ScreenerQuote>> {
    let page = fetch_wire_page(client, query).await?;
    Ok(page
        .rows
        .into_iter()
        .map(|row| row.quote().clone())
        .collect())
}

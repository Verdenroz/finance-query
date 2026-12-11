use crate::adapters::yahoo::client::YahooClient;
use finance_query_base::error::Result;
use finance_query_base::models::discovery::screeners::next::{
    CustomScreenerResults, ScreenerQuery as TypedQuery,
};
use finance_query_base::models::discovery::screeners::{
    ScreenerField, ScreenerQuery, ScreenerResults,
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
    screener_type: Screener,
    count: u32,
) -> Result<ScreenerResults> {
    client.get_screener(screener_type, count).await
}

/// Fetch data using a custom screener query.
///
/// Delegates to [`YahooClient::custom_screener`] for the typed result.
pub async fn fetch_custom<F: ScreenerField>(
    client: &YahooClient,
    query: ScreenerQuery<F>,
) -> Result<ScreenerResults> {
    client.custom_screener(query).await
}

/// Runs a typed custom screener query and returns one page of rows.
pub async fn fetch_page<F: WireField>(
    client: &YahooClient,
    query: &TypedQuery<F>,
) -> Result<CustomScreenerResults<F>> {
    let body = client
        .custom_screener_raw(&WireQuery::from_query(query)?)
        .await?;
    decode::decode_page(body, &query.columns)
}

pub(crate) async fn fetch_wire(client: &YahooClient, query: &WireQuery) -> Result<ScreenerResults> {
    let json = client.custom_screener_raw(query).await?;
    ScreenerResults::from_custom_response(json).map_err(|context| {
        finance_query_base::error::FinanceError::ResponseStructure {
            field: "custom_screener".to_string(),
            context,
        }
    })
}

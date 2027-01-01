//! Yahoo parsers exposed to `benches/` through `__bench`.

use crate::adapters::yahoo::quote::quotes::parse_quotes_batch;
use crate::streaming::yahoo::pricing::{MarketHoursTypeProto, PricingData, QuoteTypeProto};
use finance_query_base::models::quote::Quote;
use finance_query_base::support::streaming::update::PriceUpdate;

/// A base64 pricing frame shaped like a live equity tick.
pub fn pricing_frame() -> String {
    let data = PricingData {
        id: "AAPL".into(),
        price: 189.5,
        time: 1_700_000_000_000,
        currency: "USD".into(),
        exchange: "NMS".into(),
        quote_type: QuoteTypeProto::Equity as i32,
        market_hours: MarketHoursTypeProto::RegularMarket as i32,
        change_percent: -0.25,
        day_volume: 51_234_567,
        day_high: 190.1,
        day_low: 188.2,
        change: -0.48,
        short_name: "Apple Inc.".into(),
        open_price: 189.0,
        previous_close: 189.98,
        bid: 189.25,
        bid_size: 4,
        ask: 189.75,
        ask_size: 2,
        price_hint: 2,
        ..Default::default()
    };
    base64::Engine::encode(
        &base64::engine::general_purpose::STANDARD,
        prost::Message::encode_to_vec(&data),
    )
}

/// Decode a base64 pricing frame into the public update type.
pub fn decode_pricing(encoded: &str) -> Option<PriceUpdate> {
    PricingData::from_base64(encoded)
        .ok()
        .map(PriceUpdate::from)
}

/// Run a Yahoo WebSocket text frame through the stream handler and return
/// the update it broadcast.
pub fn handle_text_frame(text: &str) -> Option<PriceUpdate> {
    let (tx, mut rx) = tokio::sync::broadcast::channel(1);
    crate::streaming::yahoo::handle_text_message(text, &tx, &Default::default()).ok()?;
    rx.try_recv().ok()
}

/// Parse a Yahoo batch-quote body and convert each row to a [`Quote`].
pub fn parse_quote_batch(body: &[u8]) -> finance_query_base::Result<Vec<(String, Quote)>> {
    Ok(parse_quotes_batch(body)?
        .into_iter()
        .map(|(symbol, response)| (symbol, Quote::from_response(&response, None, None)))
        .collect())
}

/// Parse a Yahoo chart body into a [`Chart`](finance_query_base::models::chart::Chart).
pub fn parse_chart(
    body: &[u8],
) -> finance_query_base::Result<finance_query_base::models::chart::Chart> {
    crate::adapters::yahoo::chart::parse_chart_data(serde_json::from_slice(body)?, "AAPL")
}

/// Parse a Yahoo quote-summary body and convert it to a [`Quote`].
pub fn parse_quote_summary(body: &[u8]) -> finance_query_base::Result<Quote> {
    let response = crate::adapters::yahoo::quote::summary::parse_summary(
        serde_json::from_slice(body)?,
        "AAPL",
    )?;
    Ok(Quote::from_response(&response, None, None))
}

/// Parse a Yahoo search body into [`SearchResults`](finance_query_base::models::discovery::search::SearchResults).
pub fn parse_search(
    body: &str,
) -> finance_query_base::Result<finance_query_base::models::discovery::search::SearchResults> {
    Ok(
        serde_json::from_str::<crate::adapters::yahoo::discovery::search::SearchResultsDTO>(body)?
            .into(),
    )
}

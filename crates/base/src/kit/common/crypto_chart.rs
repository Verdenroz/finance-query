//! Canonical [`Chart`](crate::Chart) assembly shared by the keyless crypto exchange adapters.
//!
//! Binance and Kraken return different candle wire shapes (each adapter
//! converts its own), but the surrounding [`ChartMeta`](crate::ChartMeta) is identical apart from
//! the exchange's identity, so it is built in one place.

use crate::constants::{Interval, TimeRange};
use crate::init;
use crate::models::chart::{Candle, Chart, ChartMeta};
use crate::models::quote::QuoteType;
use crate::providers::Provider;

/// How an exchange names itself in canonical chart metadata.
pub struct CryptoExchange {
    /// The routed provider the candles came from.
    pub provider: Provider,
    /// Uppercase exchange code (e.g. `"BINANCE"`).
    pub code: &'static str,
    /// Display name (e.g. `"Binance"`).
    pub name: &'static str,
}

/// Assemble a [`Chart`] around a crypto candle series.
///
/// `quote_currency` is the pair's quote asset in the library's spelling. Each
/// exchange derives it from its own market symbol before calling.
pub fn crypto_chart(
    exchange: &CryptoExchange,
    symbol: &str,
    quote_currency: Option<String>,
    candles: Vec<Candle>,
    interval: Option<Interval>,
    range: Option<TimeRange>,
) -> Chart {
    init!(Chart {
        symbol: symbol.to_string(),
        meta: init!(ChartMeta {
            symbol: symbol.to_string(),
            currency: quote_currency,
            exchange_name: Some(exchange.code.to_string()),
            full_exchange_name: Some(exchange.name.to_string()),
            instrument_type: Some(QuoteType::Cryptocurrency),
            regular_market_time: candles.last().map(|c| c.timestamp),
            regular_market_price: candles.last().map(|c| c.close),
            data_granularity: interval,
            range: range,
            provider_id: Some(exchange.provider),
            ..Default::default()
        }),
        candles,
        interval,
        range,
        provider_id: Some(exchange.provider),
    })
}

/// The unix-second start of `range` ending at `now`: January 1 of `now`'s UTC
/// year for [`TimeRange::YearToDate`], and
/// [`TimeRange::approx_duration_secs`] before `now` otherwise.
pub fn range_start(range: TimeRange, now: i64) -> i64 {
    use chrono::{Datelike, TimeZone, Utc};
    match range {
        TimeRange::YearToDate => Utc
            .timestamp_opt(now, 0)
            .single()
            .and_then(|t| Utc.with_ymd_and_hms(t.year(), 1, 1, 0, 0, 0).single())
            .map_or(now, |jan_1| jan_1.timestamp()),
        _ => now - range.approx_duration_secs(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_candle_is_not_reported_as_the_first_trade() {
        let exchange = CryptoExchange {
            provider: Provider::Yahoo,
            code: "BINANCE",
            name: "Binance",
        };
        let candle = init!(Candle {
            timestamp: 1_797_302_900,
            close: 1.0,
            ..Default::default()
        });
        let chart = crypto_chart(&exchange, "BTC-USD", None, vec![candle], None, None);
        assert_eq!(chart.meta.first_trade_date, None);
        assert_eq!(chart.meta.regular_market_time, Some(1_797_302_900));
    }

    #[test]
    fn year_to_date_starts_on_january_first_utc() {
        // 2026-12-15T02:48:20Z and 2026-01-01T00:00:00Z.
        assert_eq!(
            range_start(TimeRange::YearToDate, 1_797_302_900),
            1_767_225_600
        );
        assert_eq!(
            range_start(TimeRange::YearToDate, 1_767_225_600),
            1_767_225_600
        );
    }

    #[test]
    fn other_ranges_count_back_their_approximate_span() {
        assert_eq!(
            range_start(TimeRange::OneMonth, 1_797_302_900),
            1_797_302_900 - 30 * 86_400
        );
    }
}

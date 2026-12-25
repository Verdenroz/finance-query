//! Crypto snapshot endpoints: single ticker.

use finance_query_base::error::Result;
use finance_query_base::init;
use finance_query_base::models::crypto::CryptoQuote;

use super::super::models::*;
use super::super::{build_client, encode_ticker};

/// Fetch snapshot for a single crypto ticker.
///
/// * `ticker` - Crypto ticker symbol with `X:` prefix (e.g., `"X:BTCUSD"`)
pub async fn crypto_snapshot(ticker: &str) -> Result<SingleSnapshotResponseDTO> {
    let client = build_client()?;
    let path = format!(
        "/v2/snapshot/locale/global/markets/crypto/tickers/{}",
        encode_ticker(ticker)
    );
    client
        .get_as(&path, &[], "crypto_snapshot", "crypto snapshot response")
        .await
}

/// Fetch crypto quote (canonical) for a currency pair.
pub async fn fetch_crypto_quote_response(from: &str, to: &str) -> Result<CryptoQuote> {
    let ticker = format!("X:{}{}", from.to_uppercase(), to.to_uppercase());
    let resp = crypto_snapshot(&ticker).await?;
    Ok(snapshot_to_quote(ticker, resp))
}

/// Map a single-ticker snapshot response to the canonical [`CryptoQuote`];
/// `price` prefers the day close, falling back to the last trade; a zero
/// close, high or low (a day with no trades yet) is no value.
///
/// The day bar's `v` counts base-asset units, so the quote-currency volume is
/// `v * vw`. A zero `vw`, as in Massive's own sample, means no volume weight.
fn snapshot_to_quote(ticker: String, resp: SingleSnapshotResponseDTO) -> CryptoQuote {
    let snap = resp.ticker;
    let day = snap.as_ref().and_then(|s| s.day.as_ref());
    init!(CryptoQuote {
        id: snap
            .as_ref()
            .and_then(|s| s.ticker.clone())
            .unwrap_or_else(|| ticker.clone()),
        symbol: snap
            .as_ref()
            .and_then(|s| s.ticker.clone())
            .unwrap_or_else(|| ticker.clone()),
        name: None,
        price: day
            .and_then(|d| d.close)
            .filter(|close| *close > 0.0)
            .or_else(|| {
                snap.as_ref()
                    .and_then(|s| s.last_trade.as_ref())
                    .and_then(|t| t.price)
                    .filter(|price| *price > 0.0)
            }),
        market_cap: None,
        volume_24h: day
            .and_then(|d| d.volume.zip(d.vwap))
            .filter(|(_, vwap)| *vwap > 0.0)
            .map(|(volume, vwap)| volume * vwap),
        change: snap.as_ref().and_then(|s| s.todays_change),
        change_percent: snap.as_ref().and_then(|s| s.todays_change_perc),
        high_24h: day.and_then(|d| d.high).filter(|high| *high > 0.0),
        low_24h: day.and_then(|d| d.low).filter(|low| *low > 0.0),
        circulating_supply: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_crypto_snapshot_mock() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock(
                "GET",
                "/v2/snapshot/locale/global/markets/crypto/tickers/X:BTCUSD",
            )
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("apiKey".into(), "test-key".into()),
            ]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "request_id": "abc123",
                    "status": "OK",
                    "ticker": {
                        "ticker": "X:BTCUSD",
                        "todaysChange": 1200.0,
                        "todaysChangePerc": 2.85,
                        "updated": 1705363200000000000_i64,
                        "day": { "o": 42000.0, "h": 43500.0, "l": 41800.0, "c": 43200.0, "v": 12345.67, "vw": 43000.0 },
                        "prevDay": { "o": 41500.0, "h": 42200.0, "l": 41000.0, "c": 42000.0, "v": 11000.0 },
                        "lastTrade": { "price": 43200.0, "size": 0.25, "exchange": 2, "sip_timestamp": 1705363200000000000_i64 },
                        "min": { "o": 43100.0, "h": 43250.0, "l": 43050.0, "c": 43200.0, "v": 50.5 }
                    }
                })
                .to_string(),
            )
            .create_async()
            .await;

        let client = super::super::super::build_test_client(&server.url()).unwrap();
        let json = client
            .get_raw(
                "/v2/snapshot/locale/global/markets/crypto/tickers/X:BTCUSD",
                &[],
            )
            .await
            .unwrap();

        let resp: SingleSnapshotResponseDTO = serde_json::from_value(json).unwrap();
        assert_eq!(resp.status.as_deref(), Some("OK"));
        let snap = resp.ticker.as_ref().unwrap();
        assert_eq!(snap.ticker.as_deref(), Some("X:BTCUSD"));
        assert!((snap.todays_change.unwrap() - 1200.0).abs() < 0.01);

        // Mocked HTTP → DTO → canonical CryptoQuote, covering the full
        // fetch_crypto_quote_response pipeline without a network call.
        let quote = snapshot_to_quote("X:BTCUSD".to_string(), resp);
        assert_eq!(quote.symbol, "X:BTCUSD");
        assert_eq!(quote.price, Some(43200.0));
        assert_eq!(quote.change, Some(1200.0));
        assert_eq!(quote.change_percent, Some(2.85));
        assert!((quote.volume_24h.unwrap() - 530_863_810.0).abs() < 1e-3);
    }

    #[test]
    fn snapshot_to_quote_maps_day_and_change_fields() {
        let resp: SingleSnapshotResponseDTO = serde_json::from_value(serde_json::json!({
            "status": "OK",
            "ticker": {
                "ticker": "X:BTCUSD",
                "todaysChange": 1200.0,
                "todaysChangePerc": 2.85,
                "day": { "o": 42000.0, "h": 43500.0, "l": 41800.0, "c": 43200.0, "v": 2.5, "vw": 40000.0 },
                "lastTrade": { "price": 43150.0 }
            }
        }))
        .unwrap();

        let quote = snapshot_to_quote("X:BTCUSD".to_string(), resp);
        assert_eq!(quote.id, "X:BTCUSD");
        assert_eq!(quote.symbol, "X:BTCUSD");
        assert_eq!(quote.price, Some(43200.0), "day close wins over last trade");
        assert_eq!(quote.volume_24h, Some(100_000.0));
        assert_eq!(quote.change, Some(1200.0));
        assert_eq!(quote.change_percent, Some(2.85));
        assert_eq!(quote.high_24h, Some(43500.0));
        assert_eq!(quote.low_24h, Some(41800.0));
    }

    #[test]
    fn volume_needs_a_volume_weighted_price() {
        let resp: SingleSnapshotResponseDTO = serde_json::from_value(serde_json::json!({
            "request_id": "ad92e92ce183112c593717f00dfebd2c",
            "status": "OK",
            "ticker": {
                "day": { "c": 16260.85, "h": 16428.4, "l": 15830.4, "o": 16418.07, "v": 105008.84231068, "vw": 0 },
                "ticker": "X:BTCUSD"
            }
        }))
        .unwrap();
        let quote = snapshot_to_quote("X:BTCUSD".to_string(), resp);
        assert_eq!(quote.price, Some(16260.85));
        assert_eq!(quote.volume_24h, None);
    }

    #[test]
    fn a_day_without_trades_has_no_range() {
        let resp: SingleSnapshotResponseDTO = serde_json::from_value(serde_json::json!({
            "status": "OK",
            "ticker": {
                "ticker": "X:BTCUSD",
                "day": { "o": 0, "h": 0, "l": 0, "c": 0, "v": 0, "vw": 0 },
                "lastTrade": { "price": 43150.0 }
            }
        }))
        .unwrap();
        let quote = snapshot_to_quote("X:BTCUSD".to_string(), resp);
        assert_eq!(quote.high_24h, None);
        assert_eq!(quote.low_24h, None);
    }

    #[test]
    fn snapshot_to_quote_falls_back_to_last_trade_price() {
        let resp: SingleSnapshotResponseDTO = serde_json::from_value(serde_json::json!({
            "status": "OK",
            "ticker": {
                "ticker": "X:BTCUSD",
                "lastTrade": { "price": 43150.0 }
            }
        }))
        .unwrap();
        let quote = snapshot_to_quote("X:BTCUSD".to_string(), resp);
        assert_eq!(quote.price, Some(43150.0));
        assert!(quote.volume_24h.is_none());
    }

    #[test]
    fn reads_the_documented_last_trade_shape() {
        let resp: SingleSnapshotResponseDTO = serde_json::from_value(serde_json::json!({
            "status": "OK",
            "ticker": {
                "ticker": "X:BTCUSD",
                "day": { "c": 0, "h": 0, "l": 0, "o": 0, "v": 0, "vw": 0 },
                "lastTrade": { "c": [2], "i": "464569520", "p": 16242.31, "s": 0.001933, "t": 1605294230780_i64, "x": 4 }
            }
        }))
        .unwrap();
        let quote = snapshot_to_quote("X:BTCUSD".to_string(), resp);
        assert_eq!(quote.price, Some(16242.31));
    }

    #[test]
    fn snapshot_to_quote_missing_ticker_falls_back_to_input() {
        let resp: SingleSnapshotResponseDTO =
            serde_json::from_value(serde_json::json!({"status": "OK"})).unwrap();
        let quote = snapshot_to_quote("X:ETHUSD".to_string(), resp);
        assert_eq!(quote.id, "X:ETHUSD");
        assert_eq!(quote.symbol, "X:ETHUSD");
        assert!(quote.price.is_none());
    }
}

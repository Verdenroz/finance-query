//! Stock time series endpoints: intraday, daily, weekly and monthly.

use finance_query_base::error::{FinanceError, Result};

use super::super::models::*;
use super::super::{build_client, unknown_symbol};

/// Helper to parse OHLCV entries from an AV time series JSON response.
pub(super) fn parse_time_series(
    json: &serde_json::Value,
    series_key: &str,
) -> Result<Vec<TimeSeriesEntryDTO>> {
    let series = json
        .as_object()
        .and_then(|obj| {
            obj.iter()
                .find(|(k, _)| k.contains(series_key) || k.starts_with("Time Series"))
                .map(|(_, v)| v)
        })
        .and_then(|v| v.as_object())
        .ok_or_else(|| {
            FinanceError::response_structure("Time Series", "Missing time series data in response")
        })?;

    let mut entries: Vec<TimeSeriesEntryDTO> = series
        .iter()
        .filter_map(|(timestamp, values)| {
            Some(TimeSeriesEntryDTO {
                timestamp: timestamp.clone(),
                open: values.get("1. open")?.as_str()?.parse().ok()?,
                high: values.get("2. high")?.as_str()?.parse().ok()?,
                low: values.get("3. low")?.as_str()?.parse().ok()?,
                close: values.get("4. close")?.as_str()?.parse().ok()?,
                volume: values.get("5. volume")?.as_str()?.parse().ok()?,
            })
        })
        .collect();

    entries.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));
    Ok(entries)
}

/// Helper to parse adjusted OHLCV entries.
fn parse_adjusted_time_series(
    json: &serde_json::Value,
    series_key: &str,
) -> Result<Vec<AdjustedTimeSeriesEntryDTO>> {
    let series = json
        .as_object()
        .and_then(|obj| {
            obj.iter()
                .find(|(k, _)| k.contains(series_key) || k.starts_with("Time Series"))
                .map(|(_, v)| v)
        })
        .and_then(|v| v.as_object())
        .ok_or_else(|| {
            FinanceError::response_structure(
                "Time Series",
                "Missing adjusted time series data in response",
            )
        })?;

    let mut entries: Vec<AdjustedTimeSeriesEntryDTO> = series
        .iter()
        .filter_map(|(timestamp, values)| {
            Some(AdjustedTimeSeriesEntryDTO {
                timestamp: timestamp.clone(),
                open: values.get("1. open")?.as_str()?.parse().ok()?,
                high: values.get("2. high")?.as_str()?.parse().ok()?,
                low: values.get("3. low")?.as_str()?.parse().ok()?,
                close: values.get("4. close")?.as_str()?.parse().ok()?,
                adjusted_close: values.get("5. adjusted close")?.as_str()?.parse().ok()?,
                volume: values.get("6. volume")?.as_str()?.parse().ok()?,
                dividend_amount: values
                    .get("7. dividend amount")
                    .and_then(|v| v.as_str()?.parse().ok())
                    .unwrap_or(0.0),
                split_coefficient: values
                    .get("8. split coefficient")
                    .and_then(|v| v.as_str()?.parse().ok()),
            })
        })
        .collect();

    entries.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));
    Ok(entries)
}

/// Extract symbol from AV Meta Data.
fn extract_symbol(json: &serde_json::Value) -> String {
    json.get("Meta Data")
        .and_then(|m| m.get("2. Symbol"))
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string()
}

/// Extract last refreshed from AV Meta Data.
fn extract_last_refreshed(json: &serde_json::Value) -> String {
    json.get("Meta Data")
        .and_then(|m| m.get("3. Last Refreshed"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

/// The "Time Zone" entry of AV Meta Data, whose numbered key differs per series.
pub(super) fn extract_time_zone(json: &serde_json::Value) -> Option<String> {
    json.get("Meta Data")?
        .as_object()?
        .iter()
        .find(|(k, _)| k.ends_with("Time Zone"))?
        .1
        .as_str()
        .map(String::from)
}

/// Fetch intraday time series data.
///
/// Returns OHLCV data at the specified interval (1min, 5min, 15min, 30min, 60min).
///
/// # Arguments
///
/// * `symbol` - Ticker symbol (e.g., `"AAPL"`)
/// * `interval` - Time interval
/// * `output_size` - `None` for compact (100 points), or specify `OutputSize::Full`
/// * `month` - `YYYY-MM` for that month's bars, or `None` for the trailing 30 days
pub async fn time_series_intraday(
    symbol: &str,
    interval: AvInterval,
    output_size: Option<OutputSize>,
    month: Option<&str>,
) -> Result<TimeSeriesDTO> {
    let client = build_client()?;
    let mut params = vec![("symbol", symbol), ("interval", interval.as_str())];
    let os_str;
    if let Some(os) = output_size {
        os_str = os.as_str().to_string();
        params.push(("outputsize", &os_str));
    }
    if let Some(month) = month {
        params.push(("month", month));
    }
    let json = client
        .get("TIME_SERIES_INTRADAY", &params)
        .await
        .map_err(|error| unknown_symbol(symbol, error))?;
    let entries = parse_time_series(&json, "Intraday")?;

    Ok(TimeSeriesDTO {
        symbol: extract_symbol(&json),
        last_refreshed: extract_last_refreshed(&json),
        time_zone: extract_time_zone(&json),
        entries,
    })
}

/// Fetch daily time series (raw, unadjusted).
pub async fn time_series_daily(
    symbol: &str,
    output_size: Option<OutputSize>,
) -> Result<TimeSeriesDTO> {
    let client = build_client()?;
    let mut params = vec![("symbol", symbol)];
    let os_str;
    if let Some(os) = output_size {
        os_str = os.as_str().to_string();
        params.push(("outputsize", &os_str));
    }
    let json = client
        .get("TIME_SERIES_DAILY", &params)
        .await
        .map_err(|error| unknown_symbol(symbol, error))?;
    let entries = parse_time_series(&json, "Daily")?;

    Ok(TimeSeriesDTO {
        symbol: extract_symbol(&json),
        last_refreshed: extract_last_refreshed(&json),
        time_zone: extract_time_zone(&json),
        entries,
    })
}

/// Fetch weekly adjusted time series.
pub async fn time_series_weekly_adjusted(symbol: &str) -> Result<AdjustedTimeSeriesDTO> {
    let client = build_client()?;
    let json = client
        .get("TIME_SERIES_WEEKLY_ADJUSTED", &[("symbol", symbol)])
        .await
        .map_err(|error| unknown_symbol(symbol, error))?;
    let entries = parse_adjusted_time_series(&json, "Weekly")?;

    Ok(AdjustedTimeSeriesDTO {
        symbol: extract_symbol(&json),
        last_refreshed: extract_last_refreshed(&json),
        time_zone: extract_time_zone(&json),
        entries,
    })
}

/// Fetch monthly adjusted time series.
pub async fn time_series_monthly_adjusted(symbol: &str) -> Result<AdjustedTimeSeriesDTO> {
    let client = build_client()?;
    let json = client
        .get("TIME_SERIES_MONTHLY_ADJUSTED", &[("symbol", symbol)])
        .await
        .map_err(|error| unknown_symbol(symbol, error))?;
    let entries = parse_adjusted_time_series(&json, "Monthly")?;

    Ok(AdjustedTimeSeriesDTO {
        symbol: extract_symbol(&json),
        last_refreshed: extract_last_refreshed(&json),
        time_zone: extract_time_zone(&json),
        entries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_time_series_daily() {
        let json: serde_json::Value = serde_json::json!({
            "Meta Data": {
                "1. Information": "Daily Prices",
                "2. Symbol": "AAPL",
                "3. Last Refreshed": "2024-01-15"
            },
            "Time Series (Daily)": {
                "2024-01-15": {
                    "1. open": "185.0900",
                    "2. high": "187.0100",
                    "3. low": "184.3500",
                    "4. close": "186.1900",
                    "5. volume": "65076600"
                },
                "2024-01-12": {
                    "1. open": "186.0600",
                    "2. high": "186.7400",
                    "3. low": "185.1900",
                    "4. close": "185.5900",
                    "5. volume": "40434100"
                }
            }
        });

        let entries = parse_time_series(&json, "Daily").unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].timestamp, "2024-01-15");
        assert!((entries[0].open - 185.09).abs() < 0.01);
        assert!((entries[0].close - 186.19).abs() < 0.01);
        assert!((entries[0].volume - 65076600.0).abs() < 1.0);
    }

    #[test]
    fn test_parse_adjusted_time_series() {
        let json: serde_json::Value = serde_json::json!({
            "Meta Data": {
                "2. Symbol": "AAPL",
                "3. Last Refreshed": "2024-01-15"
            },
            "Time Series (Daily)": {
                "2024-01-15": {
                    "1. open": "185.09",
                    "2. high": "187.01",
                    "3. low": "184.35",
                    "4. close": "186.19",
                    "5. adjusted close": "186.19",
                    "6. volume": "65076600",
                    "7. dividend amount": "0.24",
                    "8. split coefficient": "1.0"
                }
            }
        });

        let entries = parse_adjusted_time_series(&json, "Daily").unwrap();
        assert_eq!(entries.len(), 1);
        assert!((entries[0].adjusted_close - 186.19).abs() < 0.01);
        assert!((entries[0].dividend_amount - 0.24).abs() < 0.01);
        assert_eq!(entries[0].split_coefficient, Some(1.0));
    }

    #[test]
    fn test_extract_symbol() {
        let json = serde_json::json!({
            "Meta Data": { "2. Symbol": "MSFT" }
        });
        assert_eq!(extract_symbol(&json), "MSFT");
    }

    #[test]
    fn test_parse_time_series_missing_data() {
        let json = serde_json::json!({"Meta Data": {}});
        assert!(parse_time_series(&json, "Daily").is_err());
    }

    #[tokio::test]
    async fn test_daily_time_series_mock() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/")
            .match_query(mockito::Matcher::AllOf(vec![mockito::Matcher::UrlEncoded(
                "function".into(),
                "TIME_SERIES_DAILY".into(),
            )]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "Meta Data": {
                        "1. Information": "Daily Prices (open, high, low, close) for AAPL",
                        "2. Symbol": "AAPL",
                        "3. Last Refreshed": "2024-01-15",
                        "4. Output Size": "Compact",
                        "5. Time Zone": "US/Eastern"
                    },
                    "Time Series (Daily)": {
                        "2024-01-15": {
                            "1. open": "185.09",
                            "2. high": "187.01",
                            "3. low": "184.35",
                            "4. close": "186.19",
                            "5. volume": "65076600"
                        },
                        "2024-01-12": {
                            "1. open": "186.06",
                            "2. high": "186.74",
                            "3. low": "185.19",
                            "4. close": "185.59",
                            "5. volume": "40434100"
                        }
                    }
                })
                .to_string(),
            )
            .create_async()
            .await;

        let client = crate::adapters::alphavantage::build_test_client(&server.url()).unwrap();
        let json = client
            .get("TIME_SERIES_DAILY", &[("symbol", "AAPL")])
            .await
            .unwrap();

        let entries = parse_time_series(&json, "Daily").unwrap();
        assert_eq!(entries.len(), 2);

        let symbol = extract_symbol(&json);
        assert_eq!(symbol, "AAPL");
    }

    #[tokio::test]
    async fn test_weekly_time_series_mock() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/")
            .match_query(mockito::Matcher::AllOf(vec![mockito::Matcher::UrlEncoded(
                "function".into(),
                "TIME_SERIES_WEEKLY".into(),
            )]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "Meta Data": {
                        "2. Symbol": "AAPL",
                        "3. Last Refreshed": "2024-01-12"
                    },
                    "Weekly Time Series": {
                        "2024-01-12": {
                            "1. open": "186.06",
                            "2. high": "187.01",
                            "3. low": "184.35",
                            "4. close": "185.59",
                            "5. volume": "180000000"
                        }
                    }
                })
                .to_string(),
            )
            .create_async()
            .await;

        let client = crate::adapters::alphavantage::build_test_client(&server.url()).unwrap();
        let json = client
            .get("TIME_SERIES_WEEKLY", &[("symbol", "AAPL")])
            .await
            .unwrap();

        let entries = parse_time_series(&json, "Weekly").unwrap();
        assert_eq!(entries.len(), 1);
        assert!((entries[0].close - 185.59).abs() < 1e-9);
    }

    #[tokio::test]
    async fn test_monthly_time_series_mock() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/")
            .match_query(mockito::Matcher::AllOf(vec![mockito::Matcher::UrlEncoded(
                "function".into(),
                "TIME_SERIES_MONTHLY".into(),
            )]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "Meta Data": {
                        "2. Symbol": "AAPL",
                        "3. Last Refreshed": "2024-01-31"
                    },
                    "Monthly Time Series": {
                        "2024-01-31": {
                            "1. open": "185.09",
                            "2. high": "195.00",
                            "3. low": "180.00",
                            "4. close": "192.42",
                            "5. volume": "800000000"
                        }
                    }
                })
                .to_string(),
            )
            .create_async()
            .await;

        let client = crate::adapters::alphavantage::build_test_client(&server.url()).unwrap();
        let json = client
            .get("TIME_SERIES_MONTHLY", &[("symbol", "AAPL")])
            .await
            .unwrap();

        let entries = parse_time_series(&json, "Monthly").unwrap();
        assert_eq!(entries.len(), 1);
        assert!((entries[0].close - 192.42).abs() < 1e-9);
    }
}

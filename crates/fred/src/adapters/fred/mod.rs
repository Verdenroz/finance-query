//! Macro-economic data sources: FRED API and US Treasury yield curve.
//!
//! Requires the `macro` feature flag.
//!
//! # FRED (Federal Reserve Economic Data)
//!
//! Access 800k+ macro time series (CPI, Fed Funds Rate, M2, GDP, etc.).
//! Requires a free API key from <https://fred.stlouisfed.org/docs/api/api_key.html>.
//!
//! Call [`init`] at startup, or set `FRED_API_KEY`: [`series`] and the other
//! functions here read it on first use.
//!
//! # US Treasury Yields
//!
//! Daily yield curve data from the US Treasury Department. No key required.
//! Use [`treasury_yields`] directly.
//!
//! # Quick Start
//!
//! ```no_run
//! use finance_query_fred::adapters::fred;
//!
//! # async fn example() -> Result<(), Box<dyn std::error::Error>> {
//! // FRED: initialize with API key, then query any series
//! fred::init("your-fred-api-key")?;
//! let cpi = fred::series("CPIAUCSL").await?;
//! println!("CPI observations: {}", cpi.observations.len());
//!
//! // Treasury: no key required
//! let yields = fred::treasury_yields(2025).await?;
//! println!("Latest 10Y yield: {:?}", yields.last().and_then(|y| y.y10));
//! # Ok(())
//! # }
//! ```

pub(crate) mod client;
pub(crate) mod economic;
pub mod models;

use client::FredClientBuilder;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::providers::Provider;
use finance_query_base::support::rate_limiter::RateLimiter;
use finance_query_base::support::singleton::{InitOptions, provider_singleton_state};
use std::sync::Arc;
use std::time::Duration;

pub use finance_query_base::models::economic::{MacroSeries, TreasuryYield};
pub use models::ReleaseDate;

/// FRED free-tier rate limit: 120 requests/minute = 2 req/sec.
const FRED_RATE_PER_SEC: f64 = 2.0;

// Only the API key, timeout, and rate-limiter are stored. NOT the reqwest::Client
// (runtime-bound; must be rebuilt per call but share the limiter for rate limits).
provider_singleton_state!(
    name = FredSingleton,
    static_name = FRED_SINGLETON,
    rate_const = FRED_RATE_PER_SEC,
    provider_key = "fred",
    already_init_reason = "FRED client already initialized",
);

/// Initialize the global FRED client with an API key.
///
/// Optional if `FRED_API_KEY` is set: [`series`] falls back to that env var
/// on first use. A later `init` call with the same key and timeout succeeds;
/// a different key or timeout is an error.
///
/// # Arguments
///
/// * `api_key` - Your FRED API key (free at <https://fred.stlouisfed.org/docs/api/api_key.html>)
///
/// # Errors
///
/// Returns [`FinanceError::InvalidParameter`] if the key is empty, or if the
/// client is already initialized with a different key or timeout.
pub fn init(api_key: impl Into<String>) -> Result<()> {
    init_with(api_key, InitOptions::default())
}

/// Initialize the global client with an API key and custom settings.
///
/// # Errors
///
/// Returns [`FinanceError::InvalidParameter`] if the key is empty, or if the
/// client is already initialized with a different key or timeout.
pub fn init_with(api_key: impl Into<String>, options: InitOptions) -> Result<()> {
    set_singleton(api_key, options.request_timeout())
}

/// Fetch all observations for a FRED data series.
///
/// Common series IDs:
/// - `"FEDFUNDS"`: Federal Funds Rate
/// - `"CPIAUCSL"`: Consumer Price Index (all urban, seasonally adjusted)
/// - `"UNRATE"`: Unemployment Rate
/// - `"DGS10"`: 10-Year Treasury Constant Maturity Rate
/// - `"M2SL"`: M2 Money Supply
/// - `"GDP"`: US Gross Domestic Product
///
/// # Errors
///
/// Returns [`FinanceError::InvalidParameter`] for a blank `series_id`, and
/// [`FinanceError::ProviderNotConfigured`] if neither [`init`] nor
/// `FRED_API_KEY` is set.
pub async fn series(series_id: &str) -> Result<MacroSeries> {
    check_series_id(series_id)?;
    build_client()?.series(series_id).await
}

pub(crate) fn check_series_id(series_id: &str) -> Result<()> {
    if series_id.trim().is_empty() {
        return Err(FinanceError::invalid_parameter(
            "series_id",
            "must not be blank",
        ));
    }
    Ok(())
}

fn not_configured() -> FinanceError {
    FinanceError::provider_not_configured(Provider::Fred, "FRED_API_KEY")
}

/// Keeps a candidate `FRED_API_KEY` value only if it is non-blank.
fn usable_key(value: Option<String>) -> Option<String> {
    value.filter(|key| !key.trim().is_empty())
}

pub(crate) fn build_client() -> Result<client::FredClient> {
    if let Some(scoped) = finance_query_base::support::keys::scoped_key("fred") {
        let mut builder = FredClientBuilder::new(&scoped.api_key).timeout(scoped.timeout);
        if let Some(origin) = &scoped.base_url {
            builder = builder.base_url(format!("{origin}{}", client::FRED_PATH));
        }
        return builder.build_with_limiter(scoped.limiter("fred", FRED_RATE_PER_SEC));
    }
    if FRED_SINGLETON.get().is_none()
        && let Some(key) = usable_key(std::env::var("FRED_API_KEY").ok())
    {
        let _ = FRED_SINGLETON.set(FredSingleton {
            api_key: key,
            timeout: Duration::from_secs(30),
            limiter: Arc::new(RateLimiter::new(FRED_RATE_PER_SEC)),
        });
    }
    let s = FRED_SINGLETON.get().ok_or_else(not_configured)?;
    FredClientBuilder::new(&s.api_key)
        .timeout(s.timeout)
        .build_with_limiter(Arc::clone(&s.limiter))
}

pub(crate) async fn latest_observation(
    series_id: &str,
) -> Result<Option<finance_query_base::models::economic::MacroObservation>> {
    build_client()?.latest_observation(series_id).await
}

/// Fetch upcoming scheduled economic-data release dates (CPI, NFP, GDP, FOMC, …).
///
/// Returns releases scheduled from today onward, sorted ascending.
///
/// # Errors
///
/// Returns [`FinanceError::ProviderNotConfigured`] if neither [`init`] nor
/// `FRED_API_KEY` is set.
pub async fn release_dates() -> Result<Vec<ReleaseDate>> {
    let today =
        finance_query_base::support::calendar::new_york_date(chrono::Utc::now()).to_string();
    build_client()?.release_dates(&today, "9999-12-31").await
}

/// Fetch scheduled economic-data release dates over `[from, to]`.
pub(crate) async fn release_dates_between(
    from: chrono::NaiveDate,
    to: chrono::NaiveDate,
) -> Result<Vec<ReleaseDate>> {
    build_client()?
        .release_dates(&from.to_string(), &to.to_string())
        .await
}

/// Fetch US Treasury yield curve data for the given year.
///
/// No API key required. Data is published on each business day.
///
/// # Arguments
///
/// * `year` - Calendar year (e.g., `2025`). Pass the current year for recent data.
///
/// The current year (New York time), or a later one, returns an empty list
/// until Treasury publishes its first row.
pub async fn treasury_yields(year: u32) -> Result<Vec<TreasuryYield>> {
    economic::treasury::fetch_yields(year).await
}

// ============================================================================
// Canonical model conversion functions
// ============================================================================

/// Fetch canonical EconomicSeries for a FRED series ID.
pub async fn fetch_economic_series_response(
    series_id: &str,
) -> Result<finance_query_base::models::economic::EconomicSeries> {
    let series = crate::adapters::fred::series(series_id).await?;
    Ok(series_to_canonical(series))
}

/// Map a FRED [`MacroSeries`] to the canonical
/// [`EconomicSeries`](finance_query_base::models::economic::EconomicSeries).
fn series_to_canonical(
    series: MacroSeries,
) -> finance_query_base::models::economic::EconomicSeries {
    finance_query_base::init!(finance_query_base::models::economic::EconomicSeries {
        series_id: series.id,
        title: None,
        units: None,
        frequency: None,
        observations: series
            .observations
            .into_iter()
            .map(|o| finance_query_base::init!(
                finance_query_base::models::economic::MacroObservation {
                    date: o.date,
                    value: o.value,
                }
            ))
            .collect(),
    })
}

/// Fetch scheduled economic-data releases over `[from, to]` and map them to
/// provider-neutral calendar entries.
pub async fn fetch_market_calendar_response(
    from: chrono::NaiveDate,
    to: chrono::NaiveDate,
) -> Result<Vec<finance_query_base::models::calendar::market::MarketCalendarEntry>> {
    Ok(release_dates_to_calendar_entries(
        release_dates_between(from, to).await?,
    ))
}

/// Map FRED release dates to the canonical `Economic` calendar detail,
/// dropping no-data phantom fills first. FRED's release calendar reports when
/// a release happens, not its value, so every field besides `event`/`country`
/// stays `None`.
fn release_dates_to_calendar_entries(
    dates: Vec<ReleaseDate>,
) -> Vec<finance_query_base::models::calendar::market::MarketCalendarEntry> {
    use finance_query_base::models::calendar::market::{CalendarDetail, MarketCalendarEntry};

    finance_query_base::support::calendar::drop_phantom_daily_fills(dates)
        .into_iter()
        .map(|rd| {
            MarketCalendarEntry::new(
                None,
                Some(rd.date),
                finance_query_base::init!(<CalendarDetail>::Economic {
                    event: Some(rd.release_name),
                    country: Some("US".to_string()),
                    ..CalendarDetail::economic()
                }),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query_base::support::rate_limiter::RateLimiter;

    #[test]
    fn test_init_errors_on_double_init() {
        // First init may or may not succeed (could already be set from another test).
        let _ = init("test-key-1");
        let result = init("test-key-2");
        assert!(matches!(result, Err(FinanceError::InvalidParameter { .. })));
    }

    fn test_client(base_url: &str) -> client::FredClient {
        FredClientBuilder::new("test-key")
            .timeout(Duration::from_secs(5))
            .base_url(base_url)
            .build_with_limiter(Arc::new(RateLimiter::new(100.0)))
            .unwrap()
    }

    /// Mocked HTTP → `FredClient::series` → `series_to_canonical`, covering the
    /// full `fetch_economic_series_response` pipeline without a network call.
    #[tokio::test]
    async fn test_series_to_canonical_mock() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/series/observations")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("series_id".into(), "GDP".into()),
                mockito::Matcher::UrlEncoded("api_key".into(), "test-key".into()),
                mockito::Matcher::UrlEncoded("file_type".into(), "json".into()),
            ]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "observations": [
                        { "date": "2023-01-01", "value": "26144.956" },
                        { "date": "2023-04-01", "value": "." }
                    ]
                })
                .to_string(),
            )
            .create_async()
            .await;

        let series = test_client(&server.url()).series("GDP").await.unwrap();
        assert_eq!(series.id, "GDP");
        assert_eq!(series.observations.len(), 2);
        assert_eq!(series.observations[0].date.to_string(), "2023-01-01");
        assert_eq!(series.observations[0].value, Some(26144.956));
        assert_eq!(series.observations[1].value, None, "\".\" parses to None");

        let canonical = series_to_canonical(series);
        assert_eq!(canonical.series_id, "GDP");
        assert_eq!(canonical.observations.len(), 2);
        assert_eq!(canonical.observations[0].value, Some(26144.956));
        assert_eq!(canonical.observations[1].value, None);
    }

    #[tokio::test]
    async fn test_market_calendar_drops_phantom_fills() {
        let mut server = mockito::Server::new_async().await;
        let mut dates: Vec<_> = (1..=10)
            .map(|day| {
                serde_json::json!({
                    "release_id": 101,
                    "release_name": "FOMC Press Release",
                    "date": format!("2026-07-{day:02}"),
                })
            })
            .collect();
        dates.push(serde_json::json!({
            "release_id": 10,
            "release_name": "Consumer Price Index",
            "date": "2026-07-15",
        }));
        let _mock = server
            .mock("GET", "/releases/dates")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(serde_json::json!({ "release_dates": dates }).to_string())
            .create_async()
            .await;

        let releases = test_client(&server.url())
            .release_dates("2026-07-01", "2026-07-31")
            .await
            .unwrap();
        let entries = release_dates_to_calendar_entries(releases);

        assert_eq!(entries.len(), 1);
        assert_eq!(
            entries[0].date,
            chrono::NaiveDate::from_ymd_opt(2026, 7, 15)
        );
    }

    #[tokio::test]
    async fn test_series_unknown_id_maps_400_to_invalid_parameter() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/series/observations")
            .match_query(mockito::Matcher::Any)
            .with_status(400)
            .create_async()
            .await;

        let err = test_client(&server.url())
            .series("NOT_A_SERIES")
            .await
            .unwrap_err();
        assert!(matches!(err, FinanceError::InvalidParameter { .. }));
    }

    #[tokio::test]
    async fn test_invalid_key_in_400_body_maps_to_authentication_error() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/series/observations")
            .match_query(mockito::Matcher::Any)
            .with_status(400)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "error_code": 400,
                    "error_message": "Bad Request. The value for variable api_key is not registered."
                })
                .to_string(),
            )
            .create_async()
            .await;

        let err = test_client(&server.url()).series("GDP").await.unwrap_err();
        assert!(matches!(err, FinanceError::AuthenticationFailed { .. }));
    }

    #[tokio::test]
    async fn test_series_missing_observations_errors() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/series/observations")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(serde_json::json!({"error": "unexpected shape"}).to_string())
            .create_async()
            .await;

        let err = test_client(&server.url()).series("GDP").await.unwrap_err();
        assert!(matches!(err, FinanceError::ResponseStructure { .. }));
    }

    #[tokio::test]
    async fn test_release_dates_mock() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/releases/dates")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("realtime_start".into(), "2026-01-01".into()),
                mockito::Matcher::UrlEncoded("realtime_end".into(), "2026-01-31".into()),
            ]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "release_dates": [
                        {"release_id": 10, "release_name": "Consumer Price Index", "date": "2026-01-14"}
                    ]
                })
                .to_string(),
            )
            .create_async()
            .await;

        let dates = test_client(&server.url())
            .release_dates("2026-01-01", "2026-01-31")
            .await
            .unwrap();
        assert_eq!(dates.len(), 1);
        assert_eq!(dates[0].release_name, "Consumer Price Index");
        assert_eq!(
            dates[0].date,
            chrono::NaiveDate::from_ymd_opt(2026, 1, 14).unwrap()
        );
    }

    #[test]
    fn release_dates_map_to_economic_calendar_entries() {
        let dates = vec![finance_query_base::init!(ReleaseDate {
            release_id: 10,
            release_name: "Consumer Price Index".to_string(),
            date: chrono::NaiveDate::from_ymd_opt(2026, 1, 14).unwrap(),
        })];
        let entries = release_dates_to_calendar_entries(dates);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].symbol, None);
        assert_eq!(
            entries[0].date,
            chrono::NaiveDate::from_ymd_opt(2026, 1, 14)
        );
        match &entries[0].detail {
            finance_query_base::models::calendar::market::CalendarDetail::Economic {
                event,
                country,
                ..
            } => {
                assert_eq!(event.as_deref(), Some("Consumer Price Index"));
                assert_eq!(country.as_deref(), Some("US"));
            }
            other => panic!("expected Economic detail, got {other:?}"),
        }
    }

    #[test]
    fn usable_key_rejects_blank_and_missing_values() {
        assert_eq!(usable_key(None), None);
        assert_eq!(usable_key(Some(String::new())), None);
        assert_eq!(usable_key(Some("   ".to_string())), None);
        assert_eq!(
            usable_key(Some("real-key".to_string())),
            Some("real-key".to_string())
        );
    }

    #[test]
    fn an_unconfigured_fred_names_the_variable_that_configures_it() {
        assert_eq!(
            not_configured().to_string(),
            "fred is not configured; set FRED_API_KEY"
        );
    }
}

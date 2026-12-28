//! World Bank Open Data: keyless global development and macro indicators.
//!
//! Requires the `worldbank` feature flag.
//!
//! Complements FRED (US-centric, keyed) with ~1,600 indicators across 200+
//! economies. No API key and no registration; the client paces itself since
//! the World Bank publishes no documented quota.
//!
//! # Series identifiers
//!
//! The `ECONOMIC` capability takes a single string, so a World Bank series is
//! addressed as `"<COUNTRY>/<INDICATOR>"`, for example
//! `"USA/NY.GDP.MKTP.CD"` (US GDP in current US$). A bare indicator resolves
//! against the world aggregate `WLD`.

pub(crate) mod client;
pub(crate) mod economic;
pub(crate) mod models;

use std::time::Duration;

use client::WorldBankClient;
use finance_query_base::error::Result;
use finance_query_base::support::singleton::keyless_limiter;

/// Self-imposed pacing. The World Bank documents no quota but does throttle
/// abusive clients, so stay well under a burst.
const WORLDBANK_RATE_PER_SEC: f64 = 5.0;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

keyless_limiter!(rate = WORLDBANK_RATE_PER_SEC);

/// Build a client against the live API, reusing the shared token bucket.
fn client() -> Result<WorldBankClient> {
    WorldBankClient::new(DEFAULT_TIMEOUT, shared_limiter(), client::WORLDBANK_BASE)
}

pub(crate) use economic::fetch_economic_series_response;

#[cfg(test)]
mod tests {
    use super::economic::{normalize_date, split_series_id, to_canonical};

    fn day(value: &str) -> finance_query_base::NaiveDate {
        value.parse().unwrap()
    }
    use super::*;
    use finance_query_base::error::FinanceError;
    use finance_query_base::models::economic::SeriesFrequency;
    use finance_query_base::providers::Provider;
    use finance_query_base::support::rate_limiter::RateLimiter;
    use std::sync::Arc;

    fn test_client(base_url: &str) -> WorldBankClient {
        WorldBankClient::new(
            Duration::from_secs(5),
            Arc::new(RateLimiter::new(100.0)),
            base_url,
        )
        .unwrap()
    }

    fn payload() -> String {
        serde_json::json!([
            { "page": 1, "pages": 1, "per_page": 20000, "total": 3 },
            [
                {
                    "indicator": { "id": "NY.GDP.MKTP.CD", "value": "GDP (current US$)" },
                    "country": { "id": "US", "value": "United States" },
                    "countryiso3code": "USA",
                    "date": "2023",
                    "value": 27_720_700_000_000.0_f64,
                    "unit": "",
                    "obs_status": "",
                    "decimal": 0
                },
                {
                    "indicator": { "id": "NY.GDP.MKTP.CD", "value": "GDP (current US$)" },
                    "country": { "id": "US", "value": "United States" },
                    "countryiso3code": "USA",
                    "date": "2022",
                    "value": 25_744_100_000_000.0_f64,
                    "unit": "",
                    "obs_status": "",
                    "decimal": 0
                },
                {
                    "indicator": { "id": "NY.GDP.MKTP.CD", "value": "GDP (current US$)" },
                    "country": { "id": "US", "value": "United States" },
                    "countryiso3code": "USA",
                    "date": "2021",
                    "value": null,
                    "unit": "",
                    "obs_status": "",
                    "decimal": 0
                }
            ]
        ])
        .to_string()
    }

    #[test]
    fn series_id_splits_country_from_indicator() {
        assert_eq!(
            split_series_id("USA/NY.GDP.MKTP.CD"),
            ("USA".to_string(), "NY.GDP.MKTP.CD".to_string())
        );
        assert_eq!(
            split_series_id("br/SP.POP.TOTL"),
            ("BR".to_string(), "SP.POP.TOTL".to_string())
        );
    }

    #[tokio::test]
    async fn several_countries_in_one_series_are_rejected() {
        for series_id in ["all/NY.GDP.MKTP.CD", "USA;CHN/NY.GDP.MKTP.CD"] {
            assert!(matches!(
                fetch_economic_series_response(series_id).await,
                Err(FinanceError::InvalidParameter { .. })
            ));
        }
    }

    #[test]
    fn bare_indicator_defaults_to_world_aggregate() {
        assert_eq!(
            split_series_id("NY.GDP.MKTP.CD"),
            ("WLD".to_string(), "NY.GDP.MKTP.CD".to_string())
        );
    }

    #[test]
    fn periods_normalize_to_period_start_dates() {
        assert_eq!(normalize_date("2023"), Some(day("2023-01-01")));
        assert_eq!(normalize_date("2023Q1"), Some(day("2023-01-01")));
        assert_eq!(normalize_date("2023Q4"), Some(day("2023-10-01")));
        assert_eq!(normalize_date("2023M04"), Some(day("2023-04-01")));
        assert_eq!(normalize_date("FY2023"), None);
    }

    #[tokio::test]
    async fn indicator_response_maps_to_canonical_series() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/country/USA/indicator/NY.GDP.MKTP.CD")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(payload())
            .create_async()
            .await;

        let raw = test_client(&server.url())
            .indicator("USA", "NY.GDP.MKTP.CD")
            .await
            .unwrap();
        let series = to_canonical("USA/NY.GDP.MKTP.CD", raw).unwrap();

        assert_eq!(series.series_id, "USA/NY.GDP.MKTP.CD");
        assert_eq!(
            series.title.as_deref(),
            Some("GDP (current US$) — United States")
        );
        assert_eq!(series.frequency, Some(SeriesFrequency::Annual));
        // Empty `unit` strings must not become an empty-string unit.
        assert_eq!(series.units, None);
        assert_eq!(series.observations.len(), 3);
        // Reversed into chronological order.
        assert_eq!(series.observations[0].date, day("2021-01-01"));
        assert_eq!(series.observations[0].value, None);
        assert_eq!(series.observations[2].date, day("2023-01-01"));
        assert_eq!(series.observations[2].value, Some(27_720_700_000_000.0));
    }

    async fn rejection(indicator: &str, body: &str) -> FinanceError {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock(
                "GET",
                format!("/country/USA/indicator/{indicator}").as_str(),
            )
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(body)
            .create_async()
            .await;

        test_client(&server.url())
            .indicator("USA", indicator)
            .await
            .unwrap_err()
    }

    #[tokio::test]
    async fn an_unknown_indicator_is_a_missing_symbol() {
        let err = rejection(
            "NOT.A.REAL.CODE",
            r#"[{"message":[{"id":"120","key":"Invalid value","value":"The provided parameter value is not valid"}]}]"#,
        )
        .await;

        assert!(
            matches!(&err, FinanceError::SymbolNotFound { symbol: Some(s), .. } if s == "USA/NOT.A.REAL.CODE"),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn rejected_request_surfaces_the_api_message() {
        let err = rejection(
            "NY.GDP.MKTP.CD",
            r#"[{"message":[{"id":"105","key":"Service currently unavailable","value":"Try again later"}]}]"#,
        )
        .await;

        assert!(
            matches!(
                err,
                FinanceError::Server {
                    provider: Some(Provider::WorldBank),
                    ..
                }
            ),
            "{err:?}"
        );
        assert!(err.is_retriable());
        assert!(
            err.to_string().contains("Service currently unavailable"),
            "{err}"
        );
    }

    #[tokio::test]
    async fn other_rejections_carry_the_api_message() {
        let err = rejection(
            "NY.GDP.MKTP.CD",
            r#"[{"message":[{"id":"111","key":"Endpoint not found","value":"The requested endpoint was not found"}]}]"#,
        )
        .await;

        match err {
            FinanceError::Provider {
                provider, context, ..
            } => {
                assert_eq!(provider, Provider::WorldBank);
                assert!(context.contains("Endpoint not found"), "got {context}");
            }
            other => panic!("expected Provider error, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn empty_observation_list_is_a_missing_symbol() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/country/ZZZ/indicator/NY.GDP.MKTP.CD")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!([{ "page": 1, "pages": 0, "per_page": 20000, "total": 0 }, null])
                    .to_string(),
            )
            .create_async()
            .await;

        let err = test_client(&server.url())
            .indicator("ZZZ", "NY.GDP.MKTP.CD")
            .await
            .unwrap_err();
        assert!(
            matches!(err, FinanceError::SymbolNotFound { .. }),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn http_error_maps_to_external_api_error() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/country/USA/indicator/NY.GDP.MKTP.CD")
            .match_query(mockito::Matcher::Any)
            .with_status(503)
            .create_async()
            .await;

        let err = test_client(&server.url())
            .indicator("USA", "NY.GDP.MKTP.CD")
            .await
            .unwrap_err();
        assert!(
            matches!(err, FinanceError::ExternalApi { status: 503, .. }),
            "{err:?}"
        );
    }
}

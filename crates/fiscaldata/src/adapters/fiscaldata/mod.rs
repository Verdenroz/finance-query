//! US Treasury FiscalData: keyless federal fiscal statistics.
//!
//! Requires the `fiscaldata` feature flag.
//!
//! `api.fiscaldata.treasury.gov` is the primary source for federal debt,
//! interest rates, and daily Treasury statements. FRED mirrors some of it with
//! a lag and needs a key; this route is keyless with no registration.
//!
//! # Series identifiers
//!
//! Curated short names cover the common series (`"DEBT_TO_PENNY"`,
//! `"AVG_INTEREST_RATE"`, …). Anything else is reachable through the
//! passthrough form `"<dataset path>:<value column>"`, e.g.
//! `"v2/accounting/od/debt_to_penny:tot_pub_debt_out_amt"`.

pub(crate) mod client;
pub(crate) mod economic;
pub(crate) mod models;
pub(crate) mod treasurydirect;

use std::time::Duration;

use client::FiscalDataClient;
use finance_query_base::error::Result;
use finance_query_base::support::singleton::keyless_limiter;
use treasurydirect::TreasuryDirectClient;

/// Self-imposed pacing. FiscalData publishes no quota but is a small public
/// service; stay polite.
const FISCALDATA_RATE_PER_SEC: f64 = 5.0;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

keyless_limiter!(rate = FISCALDATA_RATE_PER_SEC);

/// Build a client against the live API, or the scoped endpoint's origin,
/// reusing the shared token bucket.
fn client() -> Result<FiscalDataClient> {
    FiscalDataClient::new(
        DEFAULT_TIMEOUT,
        shared_limiter(),
        format!(
            "{}{}",
            origin(client::FISCALDATA_ORIGIN),
            client::FISCALDATA_PATH
        ),
    )
}

/// [`client`], against TreasuryDirect.
fn treasurydirect() -> Result<TreasuryDirectClient> {
    TreasuryDirectClient::new(
        DEFAULT_TIMEOUT,
        shared_limiter(),
        format!(
            "{}{}",
            origin(treasurydirect::TREASURYDIRECT_ORIGIN),
            treasurydirect::SECURITIES_PATH
        ),
    )
}

fn origin(live: &str) -> String {
    finance_query_base::support::keys::scoped_key("fiscaldata")
        .and_then(|scoped| scoped.base_url)
        .unwrap_or_else(|| live.to_string())
}

pub(crate) use economic::{
    fetch_economic_series_response, fetch_treasury_auctions_response,
    fetch_upcoming_auctions_response,
};

#[cfg(test)]
mod tests {
    use super::client::FiscalDataClient;
    use super::economic::{CURATED, Resolved, parse_value, resolve, to_canonical};
    use super::*;
    use finance_query_base::error::FinanceError;
    use finance_query_base::models::economic::SeriesFrequency;
    use finance_query_base::providers::Provider;
    use finance_query_base::support::rate_limiter::RateLimiter;
    use std::sync::Arc;

    fn test_client(base_url: &str) -> FiscalDataClient {
        FiscalDataClient::new(
            Duration::from_secs(5),
            Arc::new(RateLimiter::new(100.0)),
            base_url,
        )
        .unwrap()
    }

    fn debt_payload() -> String {
        serde_json::json!({
            "data": [
                { "record_date": "2026-07-31", "tot_pub_debt_out_amt": "null" },
                { "record_date": "2026-07-30", "tot_pub_debt_out_amt": "39841114561022.68" },
                { "record_date": "2026-07-29", "tot_pub_debt_out_amt": "39799618642771.12" }
            ],
            "meta": {
                "count": 3,
                "labels": { "tot_pub_debt_out_amt": "Total Public Debt Outstanding" },
                "dataTypes": { "tot_pub_debt_out_amt": "CURRENCY" },
                "total-count": 3,
                "total-pages": 1
            },
            "links": {}
        })
        .to_string()
    }

    #[test]
    fn curated_ids_are_unique_and_uppercase() {
        let mut seen = std::collections::HashSet::new();
        for c in CURATED {
            assert!(seen.insert(c.id), "duplicate curated id {}", c.id);
            assert_eq!(c.id, c.id.to_uppercase(), "{} is not uppercase", c.id);
        }
    }

    #[test]
    fn curated_ids_resolve_case_insensitively() {
        let r = resolve("debt_to_penny").unwrap();
        match r {
            Resolved::Curated(c) => {
                assert_eq!(c.id, "DEBT_TO_PENNY");
                assert_eq!(c.value_field, "tot_pub_debt_out_amt");
            }
            _ => panic!("expected a curated match"),
        }
    }

    #[test]
    fn passthrough_form_splits_dataset_from_column() {
        let r = resolve("v2/accounting/od/debt_to_penny:debt_held_public_amt").unwrap();
        match r {
            Resolved::Passthrough {
                dataset,
                value_field,
            } => {
                assert_eq!(dataset, "v2/accounting/od/debt_to_penny");
                assert_eq!(value_field, "debt_held_public_amt");
            }
            _ => panic!("expected a passthrough"),
        }
    }

    #[test]
    fn unknown_series_id_lists_the_curated_catalogue() {
        let err = resolve("TOTALLY_MADE_UP").unwrap_err();
        match err {
            FinanceError::InvalidParameter { reason, .. } => {
                assert!(reason.contains("DEBT_TO_PENNY"), "got {reason}");
                assert!(reason.contains("passthrough"), "got {reason}");
            }
            other => panic!("expected InvalidParameter, got {other:?}"),
        }
    }

    #[test]
    fn string_encoded_numbers_and_null_sentinels_parse() {
        assert_eq!(parse_value("39841114561022.68"), Some(39841114561022.68));
        assert_eq!(parse_value("-215024135197.77"), Some(-215024135197.77));
        // FiscalData sends a missing figure as the *string* "null".
        assert_eq!(parse_value("null"), None);
        assert_eq!(parse_value(""), None);
        assert_eq!(parse_value("  "), None);
        assert_eq!(parse_value("not a number"), None);
    }

    #[tokio::test]
    async fn dataset_rows_map_to_canonical_series() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/v2/accounting/od/debt_to_penny")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(debt_payload())
            .create_async()
            .await;

        let resolved = resolve("DEBT_TO_PENNY").unwrap();
        let (rows, meta) = test_client(&server.url())
            .series(&resolved.query())
            .await
            .unwrap();
        let series = to_canonical("DEBT_TO_PENNY", &resolved, rows, &meta).unwrap();

        assert_eq!(series.series_id, "DEBT_TO_PENNY");
        assert_eq!(
            series.title.as_deref(),
            Some("Total Public Debt Outstanding")
        );
        // Curated units beat the CURRENCY data type, which can't tell dollars
        // from millions of dollars.
        assert_eq!(series.units.as_deref(), Some("US Dollars"));
        assert_eq!(series.frequency, Some(SeriesFrequency::Daily));
        assert_eq!(series.observations.len(), 3);
        assert_eq!(series.observations[0].date.to_string(), "2026-07-29");
        assert_eq!(series.observations[0].value, Some(39799618642771.12));
        assert_eq!(series.observations[2].value, None);
    }

    #[tokio::test]
    async fn truncated_series_keeps_the_newest_pages() {
        let mut server = mockito::Server::new_async().await;
        let page = |dates: [&str; 2]| {
            serde_json::json!({
                "data": dates.map(|d| serde_json::json!({
                    "record_date": d, "tot_pub_debt_out_amt": "1"
                })),
                "meta": { "total-pages": 9 }
            })
            .to_string()
        };
        let mut mocks = Vec::new();
        for (number, dates) in [
            ("1", ["2026-07-10", "2026-07-09"]),
            ("2", ["2026-07-08", "2026-07-07"]),
            ("3", ["2026-07-06", "2026-07-05"]),
            ("4", ["2026-07-04", "2026-07-03"]),
            ("5", ["2026-07-02", "2026-07-01"]),
        ] {
            mocks.push(
                server
                    .mock("GET", "/v2/accounting/od/debt_to_penny")
                    .match_query(mockito::Matcher::AllOf(vec![
                        mockito::Matcher::UrlEncoded("sort".into(), "-record_date".into()),
                        mockito::Matcher::UrlEncoded("page[number]".into(), number.into()),
                    ]))
                    .with_status(200)
                    .with_header("content-type", "application/json")
                    .with_body(page(dates))
                    .create_async()
                    .await,
            );
        }

        let (rows, _) = test_client(&server.url())
            .series(&resolve("DEBT_TO_PENNY").unwrap().query())
            .await
            .unwrap();
        let dates: Vec<&str> = rows.iter().map(|r| r["record_date"].as_str()).collect();
        assert_eq!(dates.len(), 10);
        assert_eq!(dates.first(), Some(&"2026-07-01"));
        assert_eq!(dates.last(), Some(&"2026-07-10"));
    }

    #[tokio::test]
    async fn filtered_series_sends_the_curated_filter() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/v2/accounting/od/avg_interest_rates")
            .match_query(mockito::Matcher::UrlEncoded(
                "filter".into(),
                "security_desc:eq:Total Interest-bearing Debt".into(),
            ))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "data": [{ "record_date": "2026-06-30", "avg_interest_rate_amt": "3.383" }],
                    "meta": {
                        "labels": { "avg_interest_rate_amt": "Average Interest Rate Amount" },
                        "dataTypes": { "avg_interest_rate_amt": "PERCENTAGE" },
                        "total-pages": 1
                    }
                })
                .to_string(),
            )
            .create_async()
            .await;

        let resolved = resolve("AVG_INTEREST_RATE").unwrap();
        let (rows, meta) = test_client(&server.url())
            .series(&resolved.query())
            .await
            .unwrap();
        let series = to_canonical("AVG_INTEREST_RATE", &resolved, rows, &meta).unwrap();
        assert_eq!(series.units.as_deref(), Some("Percent"));
        assert_eq!(series.observations[0].value, Some(3.383));
    }

    #[tokio::test]
    async fn operating_cash_balance_reads_each_days_closing_balance() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/v1/accounting/dts/operating_cash_balance")
            .match_query(mockito::Matcher::UrlEncoded(
                "filter".into(),
                "account_type:eq:Treasury General Account (TGA) Closing Balance".into(),
            ))
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "data": [{ "record_date": "2026-12-01", "open_today_bal": "942107" }],
                    "meta": {
                        "labels": { "open_today_bal": "Opening Balance Today" },
                        "dataTypes": { "open_today_bal": "CURRENCY" },
                        "total-pages": 1
                    }
                })
                .to_string(),
            )
            .create_async()
            .await;

        let resolved = resolve("OPERATING_CASH_BALANCE").unwrap();
        let (rows, meta) = test_client(&server.url())
            .series(&resolved.query())
            .await
            .unwrap();
        let series = to_canonical("OPERATING_CASH_BALANCE", &resolved, rows, &meta).unwrap();
        assert_eq!(series.observations[0].value, Some(942_107.0));
    }

    #[test]
    fn passthrough_of_a_dataset_stacking_series_per_date_is_rejected() {
        let id = "v2/accounting/od/avg_interest_rates:avg_interest_rate_amt";
        let rows = [
            ("2026-06-30", "3.383"),
            ("2026-06-30", "3.112"),
            ("2026-05-31", "3.371"),
        ]
        .into_iter()
        .map(|(date, value)| {
            [
                ("record_date".to_string(), date.to_string()),
                ("avg_interest_rate_amt".to_string(), value.to_string()),
            ]
            .into_iter()
            .collect()
        })
        .collect();
        let resolved = resolve(id).unwrap();
        let err = to_canonical(id, &resolved, rows, &Default::default()).unwrap_err();
        assert!(
            matches!(&err, FinanceError::InvalidParameter { .. }),
            "{err:?}"
        );
        let message = err.to_string();
        assert!(
            message.contains("v2/accounting/od/avg_interest_rates"),
            "{message}"
        );
        assert!(message.contains("several series per date"), "{message}");
    }

    #[tokio::test]
    async fn passthrough_units_fall_back_to_the_column_type() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/v2/accounting/od/debt_to_penny")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(debt_payload())
            .create_async()
            .await;

        let id = "v2/accounting/od/debt_to_penny:tot_pub_debt_out_amt";
        let resolved = resolve(id).unwrap();
        let (rows, meta) = test_client(&server.url())
            .series(&resolved.query())
            .await
            .unwrap();
        let series = to_canonical(id, &resolved, rows, &meta).unwrap();
        assert_eq!(series.units.as_deref(), Some("US Dollars"));
        // No curated entry means no frequency claim rather than a guessed one.
        assert_eq!(series.frequency, None);
    }

    async fn failed_query(status: usize, error: &str, message: &str) -> FinanceError {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/v2/accounting/od/debt_to_penny")
            .match_query(mockito::Matcher::Any)
            .with_status(status)
            .with_header("content-type", "application/json")
            .with_body(serde_json::json!({ "error": error, "message": message }).to_string())
            .create_async()
            .await;

        let resolved = resolve("v2/accounting/od/debt_to_penny:nope").unwrap();
        test_client(&server.url())
            .series(&resolved.query())
            .await
            .unwrap_err()
    }

    #[tokio::test]
    async fn query_error_surfaces_the_api_message() {
        for (error, message) in [
            ("Invalid Query Param", "Invalid query parameter 'fields'."),
            ("Bad Request", "Field 'nope' does not exist."),
        ] {
            match failed_query(400, error, message).await {
                FinanceError::InvalidParameter { param, reason, .. } => {
                    assert_eq!(param, "series_id");
                    assert!(reason.contains(message), "got {reason}");
                }
                other => panic!("expected InvalidParameter, got {other:?}"),
            }
        }
    }

    #[tokio::test]
    async fn an_unexplained_bad_request_stays_a_provider_error() {
        match failed_query(400, "Bad Request", "Something went wrong.").await {
            FinanceError::Provider {
                provider, context, ..
            } => {
                assert_eq!(provider, Provider::FiscalData);
                assert!(context.contains("Something went wrong"), "got {context}");
            }
            other => panic!("expected Provider error, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn a_missing_dataset_is_not_found_whatever_the_body_says() {
        let err = failed_query(404, "Not Found", "No such endpoint.").await;
        assert!(
            matches!(err, FinanceError::SymbolNotFound { .. }),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn a_server_error_with_a_message_stays_retriable() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/v2/accounting/od/debt_to_penny")
            .match_query(mockito::Matcher::Any)
            .with_status(500)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "error": "Internal Server Error",
                    "message": "Something went wrong."
                })
                .to_string(),
            )
            .create_async()
            .await;

        let resolved = resolve("v2/accounting/od/debt_to_penny:tot_pub_debt_out_amt").unwrap();
        let err = test_client(&server.url())
            .series(&resolved.query())
            .await
            .unwrap_err();
        assert!(err.is_retriable(), "{err:?}");
        assert!(err.to_string().contains("Something went wrong"), "{err}");
    }

    #[tokio::test]
    async fn empty_data_array_is_a_missing_symbol() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/v2/accounting/od/debt_to_penny")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(serde_json::json!({ "data": [], "meta": { "total-pages": 0 } }).to_string())
            .create_async()
            .await;

        let resolved = resolve("DEBT_TO_PENNY").unwrap();
        let err = test_client(&server.url())
            .series(&resolved.query())
            .await
            .unwrap_err();
        assert!(
            matches!(err, FinanceError::SymbolNotFound { .. }),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn multi_page_series_is_followed_to_the_end() {
        let mut server = mockito::Server::new_async().await;
        let _p1 = server
            .mock("GET", "/v2/accounting/od/debt_to_penny")
            .match_query(mockito::Matcher::UrlEncoded(
                "page[number]".into(),
                "1".into(),
            ))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "data": [{ "record_date": "2026-07-29", "tot_pub_debt_out_amt": "1.0" }],
                    "meta": { "labels": {}, "dataTypes": {}, "total-pages": 2 }
                })
                .to_string(),
            )
            .create_async()
            .await;
        let _p2 = server
            .mock("GET", "/v2/accounting/od/debt_to_penny")
            .match_query(mockito::Matcher::UrlEncoded(
                "page[number]".into(),
                "2".into(),
            ))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "data": [{ "record_date": "2026-07-30", "tot_pub_debt_out_amt": "2.0" }],
                    "meta": { "labels": {}, "dataTypes": {}, "total-pages": 2 }
                })
                .to_string(),
            )
            .create_async()
            .await;

        let resolved = resolve("DEBT_TO_PENNY").unwrap();
        let (rows, _) = test_client(&server.url())
            .series(&resolved.query())
            .await
            .unwrap();
        assert_eq!(rows.len(), 2, "pagination stopped after the first page");
    }
}

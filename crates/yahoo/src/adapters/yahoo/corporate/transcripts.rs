//! Earnings transcript endpoint
//!
//! Fetches earnings call transcripts from Yahoo Finance.
//! Supports fetching by symbol with optional quarter/year filters.

use super::transcript_wire::TranscriptDTO;
use crate::adapters::yahoo::client::YahooClient;
use crate::adapters::yahoo::wire::QuoteTypeResponse;
use crate::scrapers::yahoo_earnings::{EarningsCall, scrape_earnings_calls};
use finance_query_base::FiscalQuarter;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::models::corporate::earnings_transcript::EarningsTranscript;

/// Fetch earnings call transcript by event ID and company ID (low-level)
///
/// Most users should use `fetch_for_symbol` instead.
pub(crate) async fn fetch(
    client: &YahooClient,
    symbol: &str,
    call: &EarningsCall,
    company_id: &str,
) -> Result<EarningsTranscript> {
    let url = "https://finance.yahoo.com/xhr/transcript";

    let params = [
        ("eventType", "earnings_call"),
        ("quartrId", company_id),
        ("eventId", &call.event_id),
        ("lang", &client.config().lang),
        ("region", &client.config().region),
    ];

    let response = client.request_with_params(url, &params).await?;
    let dto = YahooClient::json::<TranscriptDTO>(response).await?;
    Ok(dto.into_transcript(symbol, Some(call.url.clone())))
}

/// Get the quartr_id (company ID) for a symbol
pub(crate) async fn get_quartr_id(client: &YahooClient, symbol: &str) -> Result<String> {
    use crate::adapters::yahoo::endpoints::api;

    let url = api::quote_type(&crate::adapters::yahoo::common::yahoo_symbol(symbol));
    let response = client.request_with_crumb(&url).await?;
    let data: QuoteTypeResponse = YahooClient::json(response).await?;

    data.quote_type
        .result
        .into_iter()
        .next()
        .and_then(|r| r.quartr_id)
        .ok_or_else(|| FinanceError::symbol_not_found(symbol, "no earnings-call coverage"))
}

/// Fetch earnings transcript for a symbol
///
/// This high-level function handles all the complexity internally:
/// 1. Gets the quartr_id (company_id) from the quote_type endpoint
/// 2. Scrapes the earnings calls list to find available transcripts
/// 3. Fetches the requested transcript
///
/// # Arguments
///
/// * `client` - Yahoo Finance client
/// * `symbol` - Stock symbol (e.g., "AAPL", "MSFT")
/// * `quarter` - Optional fiscal quarter (Q1, Q2, Q3, Q4). If None with year=None, gets latest.
/// * `year` - Optional fiscal year. If None with quarter=None, gets latest.
pub async fn fetch_for_symbol(
    client: &YahooClient,
    symbol: &str,
    quarter: Option<FiscalQuarter>,
    year: Option<i32>,
) -> Result<EarningsTranscript> {
    let quartr_id = get_quartr_id(client, symbol).await?;
    let calls = scrape_earnings_calls(client.config(), symbol).await?;
    let call = find_matching_call(symbol, &calls, quarter, year)?;
    fetch(client, symbol, call, &quartr_id).await
}

/// Fetch multiple earnings transcripts for a symbol
///
/// # Arguments
///
/// * `client` - Yahoo Finance client
/// * `symbol` - Stock symbol (e.g., "AAPL", "MSFT")
/// * `limit` - Optional maximum number of transcripts. If None, fetches all.
pub async fn fetch_all_for_symbol(
    client: &YahooClient,
    symbol: &str,
    limit: Option<usize>,
) -> Result<Vec<EarningsTranscript>> {
    let quartr_id = get_quartr_id(client, symbol).await?;
    let calls = scrape_earnings_calls(client.config(), symbol).await?;

    let calls_to_fetch: Vec<_> = match limit {
        Some(n) => calls.into_iter().take(n).collect(),
        None => calls,
    };

    let fetches = calls_to_fetch.into_iter().map(|call| {
        let quartr_id = quartr_id.clone();
        async move {
            let label = format!(
                "Q{} {}",
                call.quarter.as_deref().unwrap_or("?"),
                call.year.map(|y| y.to_string()).unwrap_or_default()
            );
            (label, fetch(client, symbol, &call, &quartr_id).await)
        }
    });
    let results = keep_readable(futures::future::join_all(fetches).await)?;

    if results.is_empty() {
        return Err(FinanceError::symbol_not_found(
            symbol,
            "no earnings call transcript could be fetched",
        ));
    }

    Ok(results)
}

/// The transcripts that loaded. A failure a retry could fix (timeout, rate
/// limit, server or network error) fails the whole list; a call whose
/// transcript is missing or unreadable is skipped. When none loaded and one was
/// unreadable, the first such failure is returned.
fn keep_readable<T>(results: Vec<(String, Result<T>)>) -> Result<Vec<T>> {
    let mut kept = Vec::with_capacity(results.len());
    let mut unreadable = None;
    for (label, result) in results {
        match result {
            Ok(transcript) => kept.push(transcript),
            Err(e) if e.is_retriable() => return Err(e),
            Err(e) => {
                tracing::warn!(target: log_target!(), "Skipping transcript for {label}: {e}");
                if !e.is_not_found() {
                    unreadable.get_or_insert(e);
                }
            }
        }
    }
    match unreadable {
        Some(e) if kept.is_empty() => Err(e),
        _ => Ok(kept),
    }
}

/// Find a matching earnings call from the list
fn find_matching_call<'a>(
    symbol: &str,
    calls: &'a [EarningsCall],
    quarter: Option<FiscalQuarter>,
    year: Option<i32>,
) -> Result<&'a EarningsCall> {
    match (quarter, year) {
        (Some(q), Some(y)) => calls
            .iter()
            .find(|c| {
                c.quarter
                    .as_ref()
                    .is_some_and(|cq| cq.eq_ignore_ascii_case(q.as_str()))
                    && c.year == Some(y)
            })
            .ok_or_else(|| {
                FinanceError::symbol_not_found(symbol, format!("no earnings call for {q} {y}"))
            }),
        (Some(q), None) => calls
            .iter()
            .find(|c| {
                c.quarter
                    .as_ref()
                    .is_some_and(|cq| cq.eq_ignore_ascii_case(q.as_str()))
            })
            .ok_or_else(|| {
                FinanceError::symbol_not_found(symbol, format!("no earnings call for quarter {q}"))
            }),
        (None, Some(y)) => calls.iter().find(|c| c.year == Some(y)).ok_or_else(|| {
            FinanceError::symbol_not_found(symbol, format!("no earnings call for year {y}"))
        }),
        (None, None) => calls
            .first()
            .ok_or_else(|| FinanceError::symbol_not_found(symbol, "no earnings calls")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_retriable_failure_fails_the_list() {
        let results = vec![
            ("Q1 2026".to_string(), Ok(1)),
            (
                "Q4 2025".to_string(),
                Err(FinanceError::timeout(std::time::Duration::from_secs(30))),
            ),
        ];

        assert!(keep_readable(results).is_err());
    }

    #[test]
    fn an_unreadable_transcript_is_skipped() {
        let results = vec![
            ("Q1 2026".to_string(), Ok(1)),
            (
                "Q4 2025".to_string(),
                Err(FinanceError::response_structure("transcript", "no content")),
            ),
        ];

        assert_eq!(keep_readable(results).unwrap(), vec![1]);
    }

    #[test]
    fn test_find_matching_call_latest() {
        let calls = vec![
            EarningsCall {
                event_id: "1".to_string(),
                quarter: Some("Q4".to_string()),
                year: Some(2024),
                title: "Q4 2024".to_string(),
                url: "".to_string(),
            },
            EarningsCall {
                event_id: "2".to_string(),
                quarter: Some("Q3".to_string()),
                year: Some(2024),
                title: "Q3 2024".to_string(),
                url: "".to_string(),
            },
        ];

        let result = find_matching_call("AAPL", &calls, None, None).unwrap();
        assert_eq!(result.event_id, "1");
    }

    #[test]
    fn test_find_matching_call_specific() {
        let calls = vec![
            EarningsCall {
                event_id: "1".to_string(),
                quarter: Some("Q4".to_string()),
                year: Some(2024),
                title: "Q4 2024".to_string(),
                url: "".to_string(),
            },
            EarningsCall {
                event_id: "2".to_string(),
                quarter: Some("Q3".to_string()),
                year: Some(2024),
                title: "Q3 2024".to_string(),
                url: "".to_string(),
            },
        ];

        let result =
            find_matching_call("AAPL", &calls, Some(FiscalQuarter::Q3), Some(2024)).unwrap();
        assert_eq!(result.event_id, "2");
    }

    #[test]
    fn a_call_missing_from_the_list_is_not_found() {
        let calls = [EarningsCall {
            event_id: "1".to_string(),
            quarter: Some("Q4".to_string()),
            year: Some(2024),
            title: "Q4 2024".to_string(),
            url: String::new(),
        }];
        let wanted = [
            (&calls[..], Some(FiscalQuarter::Q1), Some(1990)),
            (&calls[..], Some(FiscalQuarter::Q1), None),
            (&calls[..], None, Some(1990)),
            (&calls[..0], None, None),
        ];

        for (calls, quarter, year) in wanted {
            let err = find_matching_call("AAPL", calls, quarter, year).unwrap_err();
            assert!(
                matches!(&err, FinanceError::SymbolNotFound { symbol: Some(s), .. } if s == "AAPL"),
                "{quarter:?} {year:?}: {err:?}"
            );
        }
    }

    const ONE_CALL: &str = "/quote/AAPL/earnings/AAPL-Q4-2024-earnings_call-218053.html";

    /// The error for a list scraped from `page` whose transcript requests get `status`.
    async fn list_error(page: &str, status: usize) -> FinanceError {
        use finance_query_base::config::ClientConfig;

        let mut server = mockito::Server::new_async().await;
        let _auth = server
            .mock("GET", mockito::Matcher::Any)
            .with_body("crumb")
            .create_async()
            .await;
        let _quote_type = server
            .mock("GET", "/v1/finance/quoteType/AAPL")
            .match_query(mockito::Matcher::Any)
            .with_header("content-type", "application/json")
            .with_body(r#"{"quoteType":{"result":[{"quartrId":"4742"}]}}"#)
            .create_async()
            .await;
        let _page = server
            .mock("GET", "/quote/AAPL")
            .with_body(page)
            .create_async()
            .await;
        let _transcript = server
            .mock("GET", "/xhr/transcript")
            .match_query(mockito::Matcher::Any)
            .with_status(status)
            .with_header("content-type", "application/json")
            .with_body("{}")
            .create_async()
            .await;
        let client = YahooClient::new(ClientConfig {
            origin: Some(server.url().into()),
            ..ClientConfig::default()
        })
        .await
        .unwrap();

        fetch_all_for_symbol(&client, "AAPL", None)
            .await
            .unwrap_err()
    }

    #[tokio::test]
    async fn a_preferred_share_asks_quote_type_for_its_yahoo_spelling() {
        use finance_query_base::config::ClientConfig;

        let mut server = mockito::Server::new_async().await;
        let _auth = server
            .mock("GET", mockito::Matcher::Any)
            .with_body("crumb")
            .create_async()
            .await;
        let quote_type = server
            .mock("GET", "/v1/finance/quoteType/T-PC")
            .match_query(mockito::Matcher::Any)
            .with_header("content-type", "application/json")
            .with_body(r#"{"quoteType":{"result":[{"quartrId":"1001"}]}}"#)
            .expect(1)
            .create_async()
            .await;
        let client = YahooClient::new(ClientConfig {
            origin: Some(server.url().into()),
            ..ClientConfig::default()
        })
        .await
        .unwrap();

        assert_eq!(get_quartr_id(&client, "TpC").await.unwrap(), "1001");
        quote_type.assert_async().await;
    }

    #[tokio::test]
    async fn a_list_with_no_calls_to_read_is_not_found() {
        let err = list_error("<html></html>", 200).await;

        assert!(err.is_not_found(), "{err:?}");
    }

    #[tokio::test]
    async fn a_list_of_missing_transcripts_is_not_found() {
        let err = list_error(ONE_CALL, 404).await;

        assert!(err.is_not_found(), "{err:?}");
    }

    #[tokio::test]
    async fn a_list_of_unreadable_transcripts_is_a_parse_failure() {
        let err = list_error(ONE_CALL, 200).await;

        assert_eq!(
            err.category(),
            finance_query_base::error::ErrorCategory::Parsing,
            "{err:?}"
        );
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_fetch_for_symbol_latest() {
        use crate::adapters::yahoo::client::YahooClient;
        use finance_query_base::config::ClientConfig;

        let client = YahooClient::new(ClientConfig::default()).await.unwrap();

        let result = fetch_for_symbol(&client, "AAPL", None, None).await;
        assert!(result.is_ok(), "Failed: {:?}", result.err());

        let transcript = result.unwrap();
        assert!(!transcript.text.is_empty());
        println!("Quarter: {:?} {:?}", transcript.quarter, transcript.year);
    }
}

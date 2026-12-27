/// Lookup endpoint
///
/// Type-filtered symbol lookup on Yahoo Finance.
/// Unlike search, lookup specializes in discovering tickers by type
/// (equity, ETF, mutual fund, index, future, currency, cryptocurrency).
use crate::adapters::yahoo::client::YahooClient;
use crate::adapters::yahoo::endpoints::api;
use finance_query_base::error::Result;
use finance_query_base::init;
pub(crate) use finance_query_base::models::discovery::lookup::LookupOptions;
use finance_query_base::models::discovery::lookup::{LookupQuote, LookupResults};
use serde::Deserialize;
use tracing::info;

#[derive(Deserialize)]
struct LookupResponseDTO {
    finance: Option<LookupFinanceDTO>,
}

#[derive(Deserialize)]
struct LookupFinanceDTO {
    result: Option<Vec<LookupResultDTO>>,
}

#[derive(Deserialize)]
struct LookupResultDTO {
    documents: Option<Vec<LookupQuote>>,
    start: Option<i32>,
    count: Option<i32>,
}

impl From<LookupResponseDTO> for LookupResults {
    fn from(raw: LookupResponseDTO) -> Self {
        let (quotes, start, count) = raw
            .finance
            .and_then(|f| f.result)
            .and_then(|r| r.into_iter().next())
            .map(|result| {
                (
                    result.documents.unwrap_or_default(),
                    result.start,
                    result.count,
                )
            })
            .unwrap_or_default();
        init!(LookupResults {
            quotes,
            start,
            count,
        })
    }
}

/// Fetch and parse lookup results in a single pass over the body.
///
/// Logo enrichment mutates the parsed tree, so that path goes through `Value`
/// and reshapes from it; the no-logo path deserializes straight from bytes.
/// Neither path serializes back to bytes.
pub(crate) async fn fetch_results(
    client: &YahooClient,
    query: &str,
    options: &LookupOptions,
) -> Result<LookupResults> {
    if query.trim().is_empty() {
        return Err(finance_query_base::error::FinanceError::invalid_parameter(
            "query",
            "Empty lookup query",
        ));
    }

    info!(target: log_target!(),
        "Looking up: {} (type: {}, count: {}, include_logo: {})",
        query, options.get_lookup_type(), options.get_count(), options.get_include_logo()
    );

    let count = options.get_count().to_string();
    let lookup_type = options.get_lookup_type().to_string();
    let fetch_pricing = options.get_fetch_pricing_data().to_string();

    // Use provided region's lang/code or fall back to client config
    let lang = options
        .get_region()
        .map(|c| c.lang().to_string())
        .unwrap_or_else(|| client.config().lang.clone());
    let region = options
        .get_region()
        .map(|c| c.region().to_string())
        .unwrap_or_else(|| client.config().region.clone());

    let params = [
        ("query", query),
        ("type", &lookup_type),
        ("start", "0"),
        ("count", &count),
        ("formatted", "false"),
        ("fetchPricingData", &fetch_pricing),
        ("lang", &lang),
        ("region", &region),
    ];

    let response = client.request_with_params(api::LOOKUP, &params).await?;

    if options.get_include_logo() {
        let json: serde_json::Value = YahooClient::json(response).await?;
        let json = enrich_with_logos(client, json).await?;
        Ok(serde_json::from_value::<LookupResponseDTO>(json)?.into())
    } else {
        Ok(
            serde_json::from_slice::<LookupResponseDTO>(&YahooClient::bytes(response).await?)?
                .into(),
        )
    }
}

/// Enrich lookup results with logo URLs by fetching from quotes endpoint
async fn enrich_with_logos(
    client: &YahooClient,
    mut json: serde_json::Value,
) -> Result<serde_json::Value> {
    // Extract symbols from the response
    let symbols: Vec<String> = json
        .get("finance")
        .and_then(|f| f.get("result"))
        .and_then(|r| r.as_array())
        .and_then(|arr| arr.first())
        .and_then(|first| first.get("documents"))
        .and_then(|docs| docs.as_array())
        .map(|docs| {
            docs.iter()
                .filter_map(|doc| doc.get("symbol").and_then(|s| s.as_str()))
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();

    if symbols.is_empty() {
        return Ok(json);
    }

    info!(target: log_target!(), "Fetching logos for {} symbols", symbols.len());

    // Fetch logos from quotes endpoint
    let symbol_refs: Vec<&str> = symbols.iter().map(|s| s.as_str()).collect();
    let logo_fields = ["logoUrl", "companyLogoUrl"];
    let logos_json = crate::adapters::yahoo::quote::quotes::fetch_with_fields(
        client,
        &symbol_refs,
        Some(&logo_fields),
        false,
        true, // include_logo = true to get logo dimensions
    )
    .await?;

    // Build a map of symbol -> logo URLs
    let logo_map: std::collections::HashMap<String, (Option<String>, Option<String>)> = logos_json
        .get("quoteResponse")
        .and_then(|qr| qr.get("result"))
        .and_then(|r| r.as_array())
        .map(|quotes| {
            quotes
                .iter()
                .filter_map(|q| {
                    let symbol = q.get("symbol")?.as_str()?.to_string();
                    let logo_url = q.get("logoUrl").and_then(|u| u.as_str()).map(String::from);
                    let company_logo_url = q
                        .get("companyLogoUrl")
                        .and_then(|u| u.as_str())
                        .map(String::from);
                    Some((symbol, (logo_url, company_logo_url)))
                })
                .collect()
        })
        .unwrap_or_default();

    // Inject logos into the lookup response
    if let Some(documents) = json
        .get_mut("finance")
        .and_then(|f| f.get_mut("result"))
        .and_then(|r| r.as_array_mut())
        .and_then(|arr| arr.first_mut())
        .and_then(|first| first.get_mut("documents"))
        .and_then(|docs| docs.as_array_mut())
    {
        for doc in documents.iter_mut() {
            if let Some(symbol) = doc.get("symbol").and_then(|s| s.as_str())
                && let Some((logo_url, company_logo_url)) = logo_map.get(symbol)
            {
                if let Some(url) = logo_url {
                    doc.as_object_mut()
                        .map(|obj| obj.insert("logoUrl".to_string(), serde_json::json!(url)));
                }
                if let Some(url) = company_logo_url {
                    doc.as_object_mut().map(|obj| {
                        obj.insert("companyLogoUrl".to_string(), serde_json::json!(url))
                    });
                }
            }
        }
    }

    Ok(json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query_base::config::ClientConfig;
    use finance_query_base::models::discovery::lookup::LookupType;

    #[test]
    fn lookup_results_parse_from_bytes() {
        // Realistic minimal lookup payload in Yahoo's actual wire shape
        // (finance.result[0].documents), including a partial document that
        // only carries `symbol` to prove optional fields tolerate absence.
        let body = br#"{
            "finance": {
                "result": [{
                    "documents": [
                        {"symbol": "AAPL", "shortName": "Apple Inc.", "quoteType": "equity"},
                        {"symbol": "APLE"}
                    ],
                    "start": 0,
                    "count": 2
                }]
            }
        }"#;

        let parsed: LookupResults = serde_json::from_slice::<LookupResponseDTO>(body)
            .unwrap()
            .into();
        assert_eq!(parsed.result_count(), 2);
        assert_eq!(parsed.quotes().len(), 2);
        assert_eq!(parsed.quotes()[0].symbol, "AAPL");
        assert_eq!(parsed.quotes()[1].short_name, None);
        assert_eq!(parsed.start, Some(0));
    }

    #[test]
    fn lookup_reads_the_percent_change_under_yahoos_key() {
        let body = br#"{"finance": {"result": [{"documents": [
            {"symbol": "AAPL", "regularMarketChange": 2.5, "regularMarketPercentChange": 1.02}
        ]}]}}"#;

        let parsed: LookupResults = serde_json::from_slice::<LookupResponseDTO>(body)
            .unwrap()
            .into();

        assert_eq!(parsed.quotes()[0].regular_market_change_percent, Some(1.02));
    }

    #[test]
    fn lookup_results_parse_from_bytes_empty_result() {
        let parsed: LookupResults =
            serde_json::from_slice::<LookupResponseDTO>(br#"{"finance": {"result": []}}"#)
                .unwrap()
                .into();
        assert!(parsed.is_empty());
        assert_eq!(parsed.start, None);
        assert_eq!(parsed.count, None);
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_fetch_lookup() {
        let client = YahooClient::new(ClientConfig::default()).await.unwrap();
        let options = LookupOptions::new().count(5);
        let result = fetch_results(&client, "Apple", &options).await;
        assert!(result.is_ok());
        assert!(!result.unwrap().quotes().is_empty());
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_fetch_lookup_equity() {
        let client = YahooClient::new(ClientConfig::default()).await.unwrap();
        let options = LookupOptions::new()
            .lookup_type(LookupType::Equity)
            .count(5);
        let result = fetch_results(&client, "NVDA", &options).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_fetch_lookup_with_logo() {
        let client = YahooClient::new(ClientConfig::default()).await.unwrap();
        let options = LookupOptions::new()
            .lookup_type(LookupType::Equity)
            .count(3)
            .include_logo(true);
        let result = fetch_results(&client, "Apple", &options).await;
        assert!(result.is_ok());
        // The enrichment path reshapes from `Value`; prove it still yields quotes.
        let results = result.unwrap();
        assert!(!results.quotes().is_empty());
    }
}

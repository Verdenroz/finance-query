/// Search endpoint
///
/// Search for quotes, news, and research reports on Yahoo Finance.
use crate::adapters::yahoo::client::YahooClient;
use crate::adapters::yahoo::endpoints::api;
use finance_query_base::error::Result;
use finance_query_base::init;
pub(crate) use finance_query_base::models::discovery::search::SearchOptions;
use finance_query_base::models::discovery::search::{
    ResearchReports, SearchNewsList, SearchQuotes, SearchResults,
};
use serde::Deserialize;
use tracing::info;

/// Search for quotes, news, and research reports
///
/// # Arguments
///
/// * `client` - The Yahoo Finance client
/// * `query` - Search query string
/// * `options` - Search configuration options
///
/// Same request as [`fetch`], but hands back the raw body so callers can
/// deserialize straight into a typed struct instead of via `serde_json::Value`.
pub(crate) async fn fetch_bytes(
    client: &YahooClient,
    query: &str,
    options: &SearchOptions,
) -> Result<impl std::ops::Deref<Target = [u8]>> {
    if query.trim().is_empty() {
        return Err(finance_query_base::error::FinanceError::invalid_parameter(
            "query",
            "Empty search query",
        ));
    }

    info!(target: log_target!(), "Searching for: {} (options: {:?})", query, options);

    let quotes_count = options.get_quotes_count().to_string();
    let news_count = options.get_news_count().to_string();
    let fuzzy = options.get_enable_fuzzy_query().to_string();
    let logo = options.get_enable_logo_url().to_string();
    let research = options.get_enable_research_reports().to_string();
    let cultural = options.get_enable_cultural_assets().to_string();
    let recommend = options.get_recommend_count().to_string();

    // Use provided regions's lang/code or fall back to client config
    let lang = options
        .get_region()
        .map(|c| c.lang().to_string())
        .unwrap_or_else(|| client.config().lang.clone());
    let region = options
        .get_region()
        .map(|c| c.region().to_string())
        .unwrap_or_else(|| client.config().region.clone());

    let params = [
        ("q", query),
        ("lang", &lang),
        ("region", &region),
        ("quotesCount", &quotes_count),
        ("newsCount", &news_count),
        ("enableFuzzyQuery", &fuzzy),
        ("enableLogoUrl", &logo),
        ("enableResearchReports", &research),
        ("enableCulturalAssets", &cultural),
        ("recommendedCount", &recommend),
        ("listsCount", "0"),         // Disable Yahoo-specific lists
        ("enableNavLinks", "false"), // Disable Yahoo navigation links
        ("enableEnhancedTrivialQuery", "true"),
    ];

    let response = client.request_with_params(api::SEARCH, &params).await?;

    YahooClient::bytes(response).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SearchResultsDTO {
    count: Option<i32>,
    #[serde(default, deserialize_with = "quotes_with_symbols")]
    quotes: SearchQuotes,
    #[serde(default)]
    news: SearchNewsList,
    #[serde(default, deserialize_with = "reports_in_seconds")]
    research_reports: ResearchReports,
    total_time: Option<i64>,
}

/// Yahoo also matches entities with no listing, such as private companies,
/// and sends them without a symbol. Those hits are left out.
fn quotes_with_symbols<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<SearchQuotes, D::Error> {
    let hits = Vec::<serde_json::Value>::deserialize(deserializer)?;
    hits.into_iter()
        .filter(|hit| {
            hit.get("symbol")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|symbol| !symbol.trim().is_empty())
        })
        .map(|hit| serde_json::from_value(hit).map_err(serde::de::Error::custom))
        .collect::<std::result::Result<Vec<_>, _>>()
        .map(SearchQuotes)
}

/// Yahoo dates research reports in epoch milliseconds.
fn reports_in_seconds<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<ResearchReports, D::Error> {
    let mut reports = ResearchReports::deserialize(deserializer)?;
    for report in &mut reports.0 {
        report.report_date = report.report_date.map(|ms| ms.div_euclid(1000));
    }
    Ok(reports)
}

impl From<SearchResultsDTO> for SearchResults {
    fn from(dto: SearchResultsDTO) -> Self {
        init!(SearchResults {
            count: dto.count,
            quotes: dto.quotes,
            news: dto.news,
            research_reports: dto.research_reports,
            total_time: dto.total_time,
        })
    }
}

/// Parse a Yahoo search body into [`SearchResults`].
pub(crate) fn parse(body: &[u8]) -> Result<SearchResults> {
    Ok(serde_json::from_slice::<SearchResultsDTO>(body)?.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query_base::config::ClientConfig;

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_fetch_search() {
        let client = YahooClient::new(ClientConfig::default()).await.unwrap();
        let options = SearchOptions::new().quotes_count(5);
        let bytes = fetch_bytes(&client, "Apple", &options).await.unwrap();
        let results: finance_query_base::models::discovery::search::SearchResults =
            serde_json::from_slice(&bytes).unwrap();
        assert!(!results.quotes.0.is_empty());
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_fetch_search_with_news() {
        let client = YahooClient::new(ClientConfig::default()).await.unwrap();
        let options = SearchOptions::new()
            .quotes_count(5)
            .news_count(3)
            .enable_research_reports(true);
        let bytes = fetch_bytes(&client, "NVDA", &options).await.unwrap();
        let results: finance_query_base::models::discovery::search::SearchResults =
            serde_json::from_slice(&bytes).unwrap();
        assert!(!results.quotes.0.is_empty());
    }

    #[test]
    fn search_results_parse_from_slice() {
        use finance_query_base::models::discovery::search::SearchResults;

        // Realistic minimal search payload: top-level fields plus one quote
        // that only carries the always-present `symbol`, mirroring a partial
        // Yahoo response missing most optional fields.
        let body = br#"{
            "count": 2,
            "quotes": [
                {"symbol": "AAPL", "shortName": "Apple Inc.", "quoteType": "EQUITY"},
                {"symbol": "AAPU"}
            ],
            "news": [],
            "totalTime": 42
        }"#;

        let parsed: SearchResults = serde_json::from_slice(body).unwrap();
        assert_eq!(parsed.result_count(), 2);
        assert_eq!(parsed.quotes.len(), 2);
        assert_eq!(parsed.quotes[0].symbol, "AAPL");
        assert_eq!(parsed.quotes[1].short_name, None);
        assert!(parsed.news.is_empty());
    }

    #[test]
    fn research_report_dates_become_epoch_seconds() {
        let body = br#"{"researchReports": [{"id": "r1", "reportDate": 1794603601000}]}"#;
        let parsed = parse(body).unwrap();
        assert_eq!(parsed.research_reports[0].report_date, Some(1_794_603_601));
    }

    #[test]
    fn a_hit_without_a_symbol_is_left_out() {
        let body = br#"{"quotes": [
            {"symbol": "AAPL", "shortName": "Apple Inc.", "quoteType": "EQUITY"},
            {"name": "Apple Private Co", "permalink": "apple-private"}
        ]}"#;
        let parsed = parse(body).unwrap();
        assert_eq!(parsed.quotes.len(), 1);
        assert_eq!(parsed.quotes[0].symbol, "AAPL");
    }
}

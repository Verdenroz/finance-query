use finance_query_base::Provider;
/// News adapter for Yahoo Finance provider.
///
/// Wraps the StockAnalysis news scraper and sets Yahoo provider_id.
use finance_query_base::error::Result;
use finance_query_base::init;
use finance_query_base::models::corporate::news::News;

/// Fetch news for a symbol using the StockAnalysis scraper.
///
/// Scrapes stockanalysis.com for news articles and annotates
/// each article with the Yahoo Finance provider identifier.
pub(crate) async fn fetch_news(symbol: &str) -> Result<Vec<News>> {
    let news = crate::scrapers::stockanalysis::scrape_symbol_news(symbol).await?;
    Ok(news
        .into_iter()
        .map(|n| {
            init!(News {
                title: n.title,
                link: n.link,
                source: n.source,
                image_url: n.image_url,
                time: n.time,
                published_at: n.published_at,
                provider_id: Some(Provider::Yahoo),
            })
        })
        .collect())
}

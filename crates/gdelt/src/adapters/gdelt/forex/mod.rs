//! GDELT market-wide forex news (no per-pair vocabulary).

use finance_query_base::error::Result;
use finance_query_base::models::corporate::news::News;

const QUERY: &str = "(forex OR \"foreign exchange\" OR currency)";

const TIMESPAN: &str = "2w";

pub async fn fetch_forex_news_response(limit: u32) -> Result<Vec<News>> {
    let limit = super::check_limit(limit)?;
    let response = super::client()?
        .article_search(QUERY, TIMESPAN, limit)
        .await?;
    let now = chrono::Utc::now();
    Ok(response
        .articles
        .into_iter()
        .map(|a| super::corporate::to_news_at(a, now))
        .collect())
}

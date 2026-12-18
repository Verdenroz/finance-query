//! Stock news endpoints with sentiment analysis.

use finance_query_base::init;
use serde::{Deserialize, Serialize};

use finance_query_base::Provider;
use finance_query_base::error::Result;
use finance_query_base::models::corporate::news::News;
use finance_query_base::models::sentiment::SentimentLabel;

use super::super::build_client;
use super::super::models::PaginatedResponseDTO;

/// Publisher information.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Publisher {
    /// Publisher name.
    pub name: Option<String>,
    /// Homepage URL.
    pub homepage_url: Option<String>,
    /// Logo URL.
    pub logo_url: Option<String>,
    /// Favicon URL.
    pub favicon_url: Option<String>,
}

/// Sentiment insight.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct InsightDTO {
    /// Ticker symbol.
    pub ticker: Option<String>,
    /// Sentiment label (e.g., `"positive"`, `"negative"`, `"neutral"`).
    pub sentiment: Option<String>,
    /// Sentiment reasoning.
    pub sentiment_reasoning: Option<String>,
}

/// News article.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct NewsArticle {
    /// Article ID.
    pub id: Option<String>,
    /// Publisher.
    pub publisher: Option<Publisher>,
    /// Article title.
    pub title: Option<String>,
    /// Author.
    pub author: Option<String>,
    /// Published UTC timestamp.
    pub published_utc: Option<String>,
    /// Article URL.
    pub article_url: Option<String>,
    /// Image URL.
    pub image_url: Option<String>,
    /// Description.
    pub description: Option<String>,
    /// Keywords.
    pub keywords: Option<Vec<String>>,
    /// Related tickers.
    pub tickers: Option<Vec<String>>,
    /// AMP URL.
    pub amp_url: Option<String>,
    /// Sentiment insights.
    pub insights: Option<Vec<InsightDTO>>,
}

/// Fetch news articles, optionally filtered by ticker.
///
/// * `params` - Query params: `ticker`, `published_utc`, `order`, `limit`, `sort`
pub async fn stock_news(params: &[(&str, &str)]) -> Result<PaginatedResponseDTO<NewsArticle>> {
    let client = build_client()?;
    client.get("/v2/reference/news", params).await
}

/// Fetch news (canonical) for a stock ticker.
pub async fn fetch_news_response(symbol: &str) -> Result<Vec<News>> {
    let limit = "50".to_string();
    let paginated = stock_news(&[("ticker", symbol), ("limit", &limit)]).await?;
    Ok(to_news(paginated.results.unwrap_or_default()))
}

/// Map articles onto [`News`], skipping any without a title or URL.
fn to_news(articles: Vec<NewsArticle>) -> Vec<News> {
    let now = chrono::Utc::now();
    articles
        .into_iter()
        .filter_map(|a| article_to_news(a, now))
        .collect()
}

fn article_to_news(a: NewsArticle, now: chrono::DateTime<chrono::Utc>) -> Option<News> {
    Some(init!(News {
        title: a.title?,
        link: a.article_url?,
        source: a.publisher.and_then(|p| p.name),
        image: a.image_url,
        published_at: a
            .published_utc
            .as_deref()
            .and_then(|time| News::parse_published_at(time, now)),
        provider_id: Some(Provider::Massive),
    }))
}

/// Score a symbol from the sentiment insights on its 10 most recent articles.
pub async fn fetch_symbol_sentiment_response(
    symbol: &str,
) -> Result<finance_query_base::models::sentiment::SymbolSentiment> {
    let paginated = stock_news(&[("ticker", symbol), ("limit", "10")]).await?;
    Ok(score_sentiment(
        symbol,
        &paginated.results.unwrap_or_default(),
    ))
}

fn score_sentiment(
    symbol: &str,
    articles: &[NewsArticle],
) -> finance_query_base::models::sentiment::SymbolSentiment {
    let sentiments: Vec<&str> = articles
        .iter()
        .flat_map(|article| article.insights.iter().flatten())
        .filter(|insight| {
            insight
                .ticker
                .as_deref()
                .is_some_and(|ticker| ticker.eq_ignore_ascii_case(symbol))
        })
        .filter_map(|insight| insight.sentiment.as_deref())
        .collect();
    if sentiments.is_empty() {
        return init!(finance_query_base::models::sentiment::SymbolSentiment {
            score: None,
            label: None,
        });
    }

    let count = |label| sentiments.iter().filter(|s| **s == label).count() as f64;
    let score = (count("positive") - count("negative")) / articles.len() as f64;
    let label = if score > 0.2 {
        SentimentLabel::Bullish
    } else if score < -0.2 {
        SentimentLabel::Bearish
    } else {
        SentimentLabel::Neutral
    };
    init!(finance_query_base::models::sentiment::SymbolSentiment {
        score: Some(score),
        label: Some(label),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn articles(body: serde_json::Value) -> Vec<NewsArticle> {
        serde_json::from_value(body).unwrap()
    }

    #[test]
    fn news_keeps_the_article_image() {
        let article = articles(serde_json::json!([{
            "id": "8ec638777ca03b553ae516761c2a22ba2fdd2f37befae3ab6fdab74e9e5193eb",
            "publisher": { "name": "Investing.com" },
            "title": "Markets are underestimating Fed cuts",
            "published_utc": "2024-06-24T18:33:53Z",
            "article_url": "https://www.investing.com/news/stock-market-news/markets-are-underestimating-fed-cuts-ubs-3559968",
            "image_url": "https://i-invdn-com.investing.com/news/LYNXNPEC4I0AL_L.jpg",
            "tickers": ["UBS"]
        }]))
        .remove(0);
        let news = article_to_news(article, chrono::Utc::now()).unwrap();
        assert_eq!(
            news.image.as_deref(),
            Some("https://i-invdn-com.investing.com/news/LYNXNPEC4I0AL_L.jpg")
        );
    }

    #[test]
    fn articles_without_a_title_or_link_are_dropped() {
        for article in articles(serde_json::json!([
            { "title": "No link" },
            { "article_url": "https://example.com/untitled" }
        ])) {
            assert!(article_to_news(article, chrono::Utc::now()).is_none());
        }
    }

    #[test]
    fn sentiment_is_absent_when_no_article_rates_the_symbol() {
        let unrated = articles(serde_json::json!([
            { "title": "a", "insights": [{ "ticker": "MSFT", "sentiment": "positive" }] },
            { "title": "b" }
        ]));
        let sentiment = score_sentiment("AAPL", &unrated);
        assert_eq!(sentiment.score, None);
        assert_eq!(sentiment.label, None);
    }

    #[test]
    fn sentiment_scores_rated_articles_for_the_symbol() {
        let rated = articles(serde_json::json!([
            { "insights": [{ "ticker": "AAPL", "sentiment": "positive" }] },
            { "insights": [{ "ticker": "AAPL", "sentiment": "positive" }] },
            { "insights": [{ "ticker": "AAPL", "sentiment": "neutral" }] },
            { "title": "unrated" }
        ]));
        let sentiment = score_sentiment("aapl", &rated);
        assert_eq!(sentiment.score, Some(0.5));
        assert_eq!(sentiment.label, Some(SentimentLabel::Bullish));
    }

    #[test]
    fn articles_map_to_news_and_untitled_ones_are_skipped() {
        let articles: Vec<NewsArticle> = serde_json::from_str(
            r#"[
                {"title": "Kept", "article_url": "https://example.com/k",
                 "published_utc": "2024-01-15T12:00:00Z", "image_url": "https://example.com/i.jpg",
                 "publisher": {"name": "Benzinga"}},
                {"article_url": "https://example.com/untitled"},
                {"title": "No link"}
            ]"#,
        )
        .unwrap();

        let news = to_news(articles);
        assert_eq!(news.len(), 1);
        assert_eq!(news[0].source.as_deref(), Some("Benzinga"));
        assert_eq!(news[0].image.as_deref(), Some("https://example.com/i.jpg"));
        assert_eq!(news[0].published_at, Some(1_705_320_000));
        assert_eq!(news[0].provider_id, Some(Provider::Massive));
    }
}

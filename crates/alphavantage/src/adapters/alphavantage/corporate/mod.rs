//! Alpha Intelligence endpoints: news sentiment, earnings call transcripts, top movers.

use finance_query_base::error::{FinanceError, Result};
use finance_query_base::init;
use finance_query_base::support::common::dates::{midnight_epoch, parse_date};
use finance_query_base::support::common::percent::strip_percent;

use super::build_client;
use super::models::*;

pub mod insider;
pub use insider::fetch_insider_trades_response;

/// Fetch market news and sentiment for given tickers and/or topics.
///
/// # Arguments
///
/// * `tickers` - Optional slice of ticker symbols to filter (e.g., `&["AAPL", "MSFT"]`)
/// * `topics` - Optional slice of topics (e.g., `&["technology", "earnings"]`)
/// * `limit` - Maximum number of articles (default 50, max 1000)
pub async fn news_sentiment(
    tickers: Option<&[&str]>,
    topics: Option<&[&str]>,
    limit: Option<u32>,
) -> Result<Vec<NewsArticleDTO>> {
    let client = build_client()?;

    let tickers_str = tickers.map(|t| t.join(","));
    let topics_str = topics.map(|t| t.join(","));
    let limit_str = limit.map(|l| l.to_string());

    let mut params: Vec<(&str, &str)> = Vec::new();
    if let Some(ref t) = tickers_str {
        params.push(("tickers", t));
    }
    if let Some(ref t) = topics_str {
        params.push(("topics", t));
    }
    if let Some(ref l) = limit_str {
        params.push(("limit", l));
    }

    let json = client.get("NEWS_SENTIMENT", &params).await?;

    let feed = json.get("feed").and_then(|v| v.as_array()).ok_or_else(|| {
        FinanceError::response_structure("feed", "Missing feed array in news sentiment response")
    })?;

    Ok(feed
        .iter()
        .filter_map(|article| {
            let ticker_sentiment = article
                .get("ticker_sentiment")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|ts| {
                            Some(TickerSentimentDTO {
                                ticker: ts.get("ticker")?.as_str()?.to_string(),
                                relevance_score: ts
                                    .get("relevancyScore")
                                    .and_then(|v| v.as_str()?.parse().ok()),
                                ticker_sentiment_score: ts
                                    .get("tickerSentimentScore")
                                    .and_then(|v| v.as_str()?.parse().ok()),
                                ticker_sentiment_label: ts
                                    .get("tickerSentimentLabel")
                                    .and_then(|v| v.as_str())
                                    .map(String::from),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();

            Some(NewsArticleDTO {
                title: article.get("title")?.as_str()?.to_string(),
                url: article.get("url")?.as_str()?.to_string(),
                time_published: article
                    .get("time_published")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                source: article
                    .get("source")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                summary: article
                    .get("summary")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                overall_sentiment_score: article
                    .get("overall_sentiment_score")
                    .and_then(|v| v.as_f64()),
                overall_sentiment_label: article
                    .get("overall_sentiment_label")
                    .and_then(|v| v.as_str())
                    .map(String::from),
                ticker_sentiment,
            })
        })
        .collect())
}

/// Fetch earnings call transcript for a symbol and quarter.
///
/// # Arguments
///
/// * `symbol` - Ticker symbol (e.g., `"AAPL"`)
/// * `quarter` - Quarter identifier in `YYYYQN` format (e.g., `"2024Q1"`)
pub async fn earnings_call_transcript(
    symbol: &str,
    quarter: &str,
) -> Result<EarningsCallTranscriptDTO> {
    let client = build_client()?;
    let json = client
        .get(
            "EARNINGS_CALL_TRANSCRIPT",
            &[("symbol", symbol), ("quarter", quarter)],
        )
        .await?;

    let transcript = json
        .get("transcript")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    Ok(EarningsCallTranscriptDTO {
        symbol: symbol.to_string(),
        quarter: quarter.to_string(),
        transcript,
    })
}

/// Fetch a canonical [`EarningsTranscript`] for a symbol. Alpha Vantage has
/// no "latest transcript" shortcut, so both `quarter` and `year` are
/// required here even though the trait signature allows either to be
/// omitted for providers that do support one.
pub(crate) async fn fetch_earnings_transcript_response(
    symbol: &str,
    quarter: Option<finance_query_base::FiscalQuarter>,
    year: Option<i32>,
) -> Result<finance_query_base::models::corporate::earnings_transcript::EarningsTranscript> {
    let (quarter, year) = match (quarter, year) {
        (Some(q), Some(y)) => (q, y),
        _ => {
            return Err(FinanceError::invalid_parameter(
                "quarter/year",
                "Alpha Vantage requires both quarter and year",
            ));
        }
    };
    let av_quarter = format!("{year}{quarter}");
    let dto = earnings_call_transcript(symbol, &av_quarter).await?;
    Ok(init!(
        finance_query_base::models::corporate::earnings_transcript::EarningsTranscript {
            symbol: Some(dto.symbol),
            quarter: Some(quarter),
            year: Some(year),
            date: None,
            title: None,
            url: None,
            text: dto.transcript,
            paragraphs: Vec::new(),
        }
    ))
}

/// Fetch top gainers, losers, and most actively traded tickers.
pub async fn top_gainers_losers() -> Result<TopMoversDTO> {
    let client = build_client()?;
    let json = client.get("TOP_GAINERS_LOSERS", &[]).await?;

    fn parse_movers(json: &serde_json::Value, key: &str) -> Vec<TopMoverTickerDTO> {
        json.get(key)
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|t| {
                        Some(TopMoverTickerDTO {
                            ticker: t.get("ticker")?.as_str()?.to_string(),
                            price: t
                                .get("price")
                                .and_then(|v| v.as_str())
                                .unwrap_or("0")
                                .to_string(),
                            change_amount: t
                                .get("change_amount")
                                .and_then(|v| v.as_str())
                                .unwrap_or("0")
                                .to_string(),
                            change_percentage: t
                                .get("change_percentage")
                                .and_then(|v| v.as_str())
                                .unwrap_or("0%")
                                .to_string(),
                            volume: t
                                .get("volume")
                                .and_then(|v| v.as_str())
                                .unwrap_or("0")
                                .to_string(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    Ok(TopMoversDTO {
        last_updated: json
            .get("last_updated")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        top_gainers: parse_movers(&json, "top_gainers"),
        top_losers: parse_movers(&json, "top_losers"),
        most_actively_traded: parse_movers(&json, "most_actively_traded"),
    })
}

// ============================================================================
// Canonical model conversion functions
// ============================================================================

/// Fetch canonical news articles for a symbol.
pub async fn fetch_news_response(
    symbol: &str,
) -> Result<Vec<finance_query_base::models::corporate::news::News>> {
    let articles = news_sentiment(Some(&[symbol]), None, Some(50)).await?;
    let now = chrono::Utc::now();
    Ok(articles
        .into_iter()
        .map(|a| {
            init!(finance_query_base::models::corporate::news::News {
                title: a.title,
                link: a.url,
                source: a.source,
                image: String::new(),
                published_at: finance_query_base::models::corporate::news::News::parse_published_at(
                    &a.time_published,
                    now,
                ),
                time: a.time_published,
                provider_id: Some(finance_query_base::Provider::AlphaVantage),
            })
        })
        .collect())
}

/// Fetch canonical chart events (dividends + splits) for a symbol.
pub async fn fetch_events_response(
    symbol: &str,
) -> Result<finance_query_base::models::chart::events::ChartEvents> {
    let divs = super::fundamentals::dividends(symbol).await?;
    let splits = super::fundamentals::splits(symbol).await?;
    Ok(events_to_canonical(divs, splits))
}

fn events_to_canonical(
    divs: Vec<DividendEventDTO>,
    splits: Vec<SplitEventDTO>,
) -> finance_query_base::models::chart::events::ChartEvents {
    let mut chart_events = finance_query_base::models::chart::events::ChartEvents::default();
    chart_events.dividends = divs
        .into_iter()
        .filter_map(|d| {
            let ts = parse_av_date(d.ex_dividend_date.as_deref()?)?;
            Some((
                ts.to_string(),
                init!(finance_query_base::models::chart::events::DividendEvent {
                    date: ts,
                    amount: d.amount?,
                }),
            ))
        })
        .collect();
    chart_events.splits = splits
        .into_iter()
        .filter_map(|s| {
            let ts = parse_av_date(s.effective_date.as_deref()?)?;
            let factor = s.split_factor?;
            Some((
                ts.to_string(),
                init!(finance_query_base::models::chart::events::SplitEvent {
                    date: ts,
                    numerator: factor,
                    denominator: 1.0,
                    split_ratio: format!("{factor}:1"),
                }),
            ))
        })
        .collect();
    chart_events
}

fn parse_av_date(date_str: &str) -> Option<i64> {
    parse_date(date_str).map(midnight_epoch)
}

/// Fetch the canonical movers list for `direction`.
///
/// Alpha Vantage returns gainers, losers, and most-active in one response;
/// the numbers arrive as strings (`"12.34"`, `"5.67%"`) and are parsed here.
pub async fn fetch_market_movers_response(
    direction: finance_query_base::models::market::performance::MoverDirection,
) -> Result<Vec<finance_query_base::models::market::performance::MoverQuote>> {
    Ok(movers_to_canonical(top_gainers_losers().await?, direction))
}

/// Select `direction`'s list and parse AV's stringly-typed numbers.
fn movers_to_canonical(
    movers: crate::adapters::alphavantage::models::TopMoversDTO,
    direction: finance_query_base::models::market::performance::MoverDirection,
) -> Vec<finance_query_base::models::market::performance::MoverQuote> {
    use finance_query_base::models::market::performance::{MoverDirection, MoverQuote};

    let list = match direction {
        MoverDirection::Gainers => movers.top_gainers,
        MoverDirection::Losers => movers.top_losers,
        MoverDirection::MostActive => movers.most_actively_traded,
        _ => Vec::new(),
    };
    list.into_iter()
        .map(|t| {
            init!(MoverQuote {
                symbol: t.ticker,
                name: None,
                price: strip_percent(&t.price),
                change: strip_percent(&t.change_amount),
                change_percent: strip_percent(&t.change_percentage),
                exchange: None,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::alphavantage::models::{TopMoverTickerDTO, TopMoversDTO};
    use finance_query_base::models::market::performance::MoverDirection;

    fn movers() -> TopMoversDTO {
        TopMoversDTO {
            last_updated: "2026-08-01 16:00:00 US/Eastern".into(),
            top_gainers: vec![TopMoverTickerDTO {
                ticker: "AAA".into(),
                price: "12.34".into(),
                change_amount: "1.50".into(),
                change_percentage: "13.85%".into(),
                volume: "1000000".into(),
            }],
            top_losers: vec![TopMoverTickerDTO {
                ticker: "BBB".into(),
                price: "5.00".into(),
                change_amount: "-0.55".into(),
                change_percentage: "-9.91%".into(),
                volume: "5".into(),
            }],
            most_actively_traded: vec![],
        }
    }

    #[test]
    fn movers_parse_string_numbers_per_direction() {
        let g = movers_to_canonical(movers(), MoverDirection::Gainers);
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].symbol, "AAA");
        assert_eq!(g[0].price, Some(12.34));
        assert_eq!(g[0].change, Some(1.50));
        assert_eq!(g[0].change_percent, Some(13.85));

        let l = movers_to_canonical(movers(), MoverDirection::Losers);
        assert_eq!(l[0].change_percent, Some(-9.91));

        assert!(movers_to_canonical(movers(), MoverDirection::MostActive).is_empty());
    }

    #[test]
    fn split_factor_becomes_a_ratio_over_one() {
        let splits = vec![
            SplitEventDTO {
                effective_date: Some("2021-11-04".into()),
                split_factor: Some(1.046),
            },
            SplitEventDTO {
                effective_date: Some("1999-05-27".into()),
                split_factor: Some(2.0),
            },
        ];
        let events = events_to_canonical(Vec::new(), splits);
        let split = &events.splits["927763200"];
        assert_eq!(split.numerator, 2.0);
        assert_eq!(split.denominator, 1.0);
        assert_eq!(split.split_ratio, "2:1");
        assert_eq!(events.splits["1635984000"].split_ratio, "1.046:1");
    }

    #[test]
    fn a_dividend_without_an_amount_is_dropped() {
        let divs = vec![DividendEventDTO {
            ex_dividend_date: Some("2026-11-10".into()),
            declaration_date: None,
            record_date: None,
            payment_date: None,
            amount: None,
        }];
        assert!(events_to_canonical(divs, Vec::new()).dividends.is_empty());
    }
}

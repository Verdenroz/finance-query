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

/// Join the `transcript` field into one text.
///
/// Alpha Vantage sends the call as an array of `{speaker, title, content}`
/// entries; each becomes a `Speaker (Title): content` paragraph. A plain
/// string is taken as is, and anything else is empty.
fn transcript_text(value: Option<&serde_json::Value>) -> String {
    match value {
        Some(serde_json::Value::String(text)) => text.clone(),
        Some(serde_json::Value::Array(entries)) => entries
            .iter()
            .filter_map(|entry| {
                let field = |key: &str| {
                    entry
                        .get(key)
                        .and_then(serde_json::Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                };
                let content = field("content")?;
                Some(match (field("speaker"), field("title")) {
                    (Some(speaker), Some(title)) => format!("{speaker} ({title}): {content}"),
                    (Some(speaker), None) => format!("{speaker}: {content}"),
                    _ => content.to_string(),
                })
            })
            .collect::<Vec<_>>()
            .join("\n\n"),
        _ => String::new(),
    }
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

    let transcript = transcript_text(json.get("transcript"));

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
    to_transcript(dto, quarter, year)
}

/// Alpha Vantage answers a quarter it has no transcript for with an empty
/// `transcript`; report that as not found so another provider can answer.
fn to_transcript(
    dto: EarningsCallTranscriptDTO,
    quarter: finance_query_base::FiscalQuarter,
    year: i32,
) -> Result<finance_query_base::models::corporate::earnings_transcript::EarningsTranscript> {
    if dto.transcript.trim().is_empty() {
        return Err(FinanceError::symbol_not_found(
            dto.symbol,
            format!("no earnings call transcript for {}", dto.quarter),
        ));
    }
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
                            price: t.get("price").and_then(|v| v.as_str()).map(String::from),
                            change_amount: t
                                .get("change_amount")
                                .and_then(|v| v.as_str())
                                .map(String::from),
                            change_percentage: t
                                .get("change_percentage")
                                .and_then(|v| v.as_str())
                                .map(String::from),
                            volume: t.get("volume").and_then(|v| v.as_str()).map(String::from),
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
                source: Some(a.source).filter(|s| !s.is_empty()),
                image: None,
                published_at: finance_query_base::models::corporate::news::News::parse_published_at(
                    &a.time_published,
                    now,
                ),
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
    use finance_query_base::models::chart::events::{ChartEvents, Dividend, Split};
    let dividends = divs
        .into_iter()
        .filter_map(|d| {
            let ts = parse_av_date(d.ex_dividend_date.as_deref()?)?;
            Some(Dividend::__new(ts, d.amount?, None))
        })
        .collect();
    let splits = splits
        .into_iter()
        .filter_map(|s| {
            let ts = parse_av_date(s.effective_date.as_deref()?)?;
            let factor = s.split_factor?;
            Some(init!(Split {
                timestamp: ts,
                numerator: factor,
                denominator: 1.0,
                ratio: format!("{factor}:1"),
                provider_id: None,
            }))
        })
        .collect();
    ChartEvents::from_parts(dividends, splits, Vec::new())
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
                price: t.price.as_deref().and_then(strip_percent),
                change: t.change_amount.as_deref().and_then(strip_percent),
                change_percent: t.change_percentage.as_deref().and_then(strip_percent),
                exchange: None,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transcript_entries_join_into_speaker_paragraphs() {
        let value = serde_json::json!([
            { "speaker": "Olympia McNerney", "title": "Investor Relations", "content": "Welcome.", "sentiment": "0.6" },
            { "speaker": "Operator", "content": "First question." },
            { "speaker": "Analyst", "title": "Bank", "content": "  " }
        ]);
        assert_eq!(
            transcript_text(Some(&value)),
            "Olympia McNerney (Investor Relations): Welcome.\n\nOperator: First question."
        );
    }

    #[test]
    fn an_empty_transcript_is_not_found() {
        let dto = |transcript: &str| EarningsCallTranscriptDTO {
            symbol: "AAPL".to_string(),
            quarter: "2024Q1".to_string(),
            transcript: transcript.to_string(),
        };
        let q1 = finance_query_base::FiscalQuarter::Q1;

        let err = to_transcript(dto(""), q1, 2024).unwrap_err();
        assert!(err.is_not_found(), "{err:?}");
        let transcript = to_transcript(dto("Operator: Welcome."), q1, 2024).unwrap();
        assert_eq!(transcript.text, "Operator: Welcome.");
    }

    #[test]
    fn a_string_transcript_is_kept_and_anything_else_is_empty() {
        assert_eq!(transcript_text(Some(&serde_json::json!("Hello"))), "Hello");
        assert_eq!(transcript_text(Some(&serde_json::json!(null))), "");
        assert_eq!(transcript_text(None), "");
    }

    use crate::adapters::alphavantage::models::{TopMoverTickerDTO, TopMoversDTO};
    use finance_query_base::models::market::performance::MoverDirection;

    fn movers() -> TopMoversDTO {
        TopMoversDTO {
            last_updated: "2026-08-01 16:00:00 US/Eastern".into(),
            top_gainers: vec![TopMoverTickerDTO {
                ticker: "AAA".into(),
                price: Some("12.34".into()),
                change_amount: Some("1.50".into()),
                change_percentage: Some("13.85%".into()),
                volume: Some("1000000".into()),
            }],
            top_losers: vec![TopMoverTickerDTO {
                ticker: "BBB".into(),
                price: Some("5.00".into()),
                change_amount: Some("-0.55".into()),
                change_percentage: None,
                volume: Some("5".into()),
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
        assert_eq!(l[0].change, Some(-0.55));
        assert_eq!(l[0].change_percent, None);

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
        let splits = events_to_canonical(Vec::new(), splits).to_splits();
        assert_eq!(splits[0].timestamp, 927_763_200);
        assert_eq!(splits[0].numerator, 2.0);
        assert_eq!(splits[0].denominator, 1.0);
        assert_eq!(splits[0].ratio, "2:1");
        assert_eq!(splits[1].ratio, "1.046:1");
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
        assert!(
            events_to_canonical(divs, Vec::new())
                .to_dividends()
                .is_empty()
        );
    }
}

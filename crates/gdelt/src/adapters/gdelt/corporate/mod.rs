//! `CORPORATE` capability for GDELT: news only. GDELT has no corporate
//! calendar (earnings/dividends/splits), so this adapter never implements
//! `fetch_events`.

use chrono::{DateTime, NaiveDateTime, Utc};
use finance_query_base::init;

use finance_query_base::error::Result;
use finance_query_base::models::corporate::news::News;

use super::models::GdeltArticle;

/// Articles requested per symbol query. Generous enough to cover a busy
/// news day without paging (the DOC API caps at 250 per call anyway).
const MAX_RECORDS: u32 = 50;

/// Lookback window for a symbol query. GDELT's `timespan` takes a bare
/// integer + unit (`h`/`d`/`w`/`m`); two weeks balances freshness against
/// still returning *something* for a quietly-traded symbol.
const TIMESPAN: &str = "2w";

/// GDELT rejects quoted phrases shorter than this with "The specified phrase
/// is too short", which rules out most US tickers (AAPL, TSLA, AMD, …).
const MIN_PHRASE_LEN: usize = 5;

/// Build the DOC 2.0 `query` parameter for a ticker symbol.
///
/// GDELT has no ticker vocabulary of its own: [`Ticker::news`](finance_query_base::Ticker::news)
/// only ever hands this a bare symbol, never a company name, so the symbol
/// itself, quoted for an exact phrase match, is the search term. This
/// favours precision over recall: it surfaces articles that print the
/// ticker verbatim (common in financial press, e.g. `"(NASDAQ: AAPL)"`)
/// rather than every article about the underlying company by name, which
/// would require a separate symbol-to-company-name lookup this adapter
/// doesn't perform.
pub(crate) fn build_query(symbol: &str) -> Result<String> {
    let symbol = symbol.trim();
    if symbol.len() < MIN_PHRASE_LEN {
        return Err(finance_query_base::error::FinanceError::invalid_parameter(
            "symbol",
            format!(
                "GDELT rejects phrase queries shorter than {MIN_PHRASE_LEN} characters, so it \
                 cannot serve news for {symbol:?}; route CORPORATE to another provider for \
                 short tickers"
            ),
        ));
    }
    Ok(format!("\"{symbol}\""))
}

/// Fetch canonical news articles for a symbol.
pub async fn fetch_news_response(symbol: &str) -> Result<Vec<News>> {
    let query = build_query(symbol)?;
    let response = super::client()?
        .article_search(&query, TIMESPAN, MAX_RECORDS)
        .await?;
    Ok(response.articles.into_iter().filter_map(to_news).collect())
}

/// Map one GDELT article onto the canonical [`News`] model; an untitled article is skipped.
pub(crate) fn to_news(article: GdeltArticle) -> Option<News> {
    Some(init!(News {
        title: article.title?,
        link: article.url,
        source: article.domain,
        image: article.socialimage,
        published_at: article
            .seendate
            .as_deref()
            .and_then(parse_seendate)
            .map(|seen| seen.timestamp()),
        provider_id: Some(finance_query_base::Provider::Gdelt),
    }))
}

/// Parse GDELT's `seendate`. The documented form is `"YYYYMMDDTHHMMSSZ"`;
/// the bare `"YYYYMMDDHHMMSS"` form (no separators) is also accepted since
/// GDELT's own request-side date parameters use it and some responses have
/// been observed to echo it back, so a format drift doesn't blank out every
/// article's time.
fn parse_seendate(seendate: &str) -> Option<DateTime<Utc>> {
    NaiveDateTime::parse_from_str(seendate, "%Y%m%dT%H%M%SZ")
        .or_else(|_| NaiveDateTime::parse_from_str(seendate, "%Y%m%d%H%M%S"))
        .ok()
        .map(|naive| naive.and_utc())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_wraps_the_symbol_in_quotes_for_an_exact_match() {
        assert_eq!(build_query("GOOGL").unwrap(), "\"GOOGL\"");
        assert_eq!(build_query(" BRK.B ").unwrap(), "\"BRK.B\"");
    }

    #[test]
    fn a_symbol_below_gdelts_phrase_minimum_is_rejected_up_front() {
        // GDELT answers "The specified phrase is too short" for these, which
        // would otherwise surface as an opaque parse error.
        for symbol in ["AAPL", "TSLA", "AMD", "F"] {
            assert!(
                matches!(
                    build_query(symbol),
                    Err(finance_query_base::error::FinanceError::InvalidParameter { .. })
                ),
                "{symbol} should be rejected"
            );
        }
    }

    #[test]
    fn iso_basic_seendate_parses() {
        assert_eq!(
            parse_seendate("20260805T113000Z"),
            Some("2026-08-05T11:30:00Z".parse().unwrap())
        );
    }

    #[test]
    fn bare_seendate_without_separators_also_parses() {
        assert_eq!(
            parse_seendate("20260805113000"),
            Some("2026-08-05T11:30:00Z".parse().unwrap())
        );
    }

    #[test]
    fn unparseable_seendate_returns_none() {
        assert_eq!(parse_seendate("not-a-date"), None);
    }

    #[test]
    fn an_untitled_article_is_skipped() {
        let article = GdeltArticle {
            url: "https://example.com/a".to_string(),
            title: None,
            seendate: None,
            domain: None,
            socialimage: None,
        };
        assert!(to_news(article).is_none());
    }

    #[test]
    fn articles_carry_the_seen_instant_and_provider() {
        let article = GdeltArticle {
            url: "https://example.com/a".to_string(),
            title: Some("Headline".to_string()),
            seendate: Some("20260805T113000Z".to_string()),
            domain: None,
            socialimage: None,
        };
        let news = to_news(article).unwrap();
        assert_eq!(news.source, None);
        assert_eq!(news.published_at, Some(1_785_929_400));
        assert_eq!(news.provider_id, Some(finance_query_base::Provider::Gdelt));
    }
}

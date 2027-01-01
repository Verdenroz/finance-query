use crate::cache::{self, Cache};
use finance_query::{FiscalQuarter, finance};

use super::{ServiceError, ServiceResult, lang_key};

/// A transcript named by quarter and year never changes. "Latest" moves to each
/// new call, so it expires with the transcript list.
fn transcript_ttl(quarter: Option<FiscalQuarter>, year: Option<i32>) -> cache::CacheTtl {
    if quarter.is_some() && year.is_some() {
        cache::ttl::TRANSCRIPT
    } else {
        cache::ttl::EARNINGS_LIST
    }
}

pub async fn get_transcript(
    cache: &Cache,
    symbol: &str,
    quarter: Option<FiscalQuarter>,
    year: Option<i32>,
    lang: Option<&str>,
) -> ServiceResult {
    let quarter_str = quarter.map_or("latest", |q| q.as_str());
    let year_str = year
        .map(|y| y.to_string())
        .unwrap_or_else(|| "latest".to_string());
    let cache_key = Cache::key(
        "transcript",
        &[
            &symbol.to_ascii_uppercase(),
            quarter_str,
            &year_str,
            lang_key(lang),
        ],
    );
    let symbol = symbol.to_string();
    let lang = lang.map(str::to_string);

    cache
        .get_or_fetch(
            &cache_key,
            transcript_ttl(quarter, year),
            cache::is_market_open(),
            || async move {
                let mut response = finance::yahoo_transcript(&symbol, quarter, year).await?;
                super::translate(&mut response, lang.as_deref()).await?;
                serde_json::to_value(&response).map_err(|e| Box::new(e) as ServiceError)
            },
        )
        .await
}

pub async fn get_transcripts(
    cache: &Cache,
    symbol: &str,
    limit: Option<u32>,
    lang: Option<&str>,
) -> ServiceResult {
    let limit_str = limit
        .map(|l| l.to_string())
        .unwrap_or_else(|| "all".to_string());
    let cache_key = Cache::key(
        "transcripts",
        &[&symbol.to_ascii_uppercase(), &limit_str, lang_key(lang)],
    );
    let symbol = symbol.to_string();
    let lang = lang.map(str::to_string);

    cache
        .get_or_fetch(
            &cache_key,
            cache::ttl::EARNINGS_LIST,
            cache::is_market_open(),
            || async move {
                let mut transcripts = finance::yahoo_transcripts(&symbol, limit).await?;
                super::translate(&mut transcripts, lang.as_deref()).await?;
                serde_json::to_value(&transcripts).map_err(|e| Box::new(e) as ServiceError)
            },
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_named_quarter_and_year_is_cached_for_a_week() {
        let week = cache::ttl::TRANSCRIPT.get(false);
        assert_eq!(
            transcript_ttl(Some(FiscalQuarter::Q2), Some(2026)).get(false),
            week
        );
        for (quarter, year) in [
            (None, None),
            (Some(FiscalQuarter::Q2), None),
            (None, Some(2026)),
        ] {
            assert!(transcript_ttl(quarter, year).get(false) < week);
        }
    }
}

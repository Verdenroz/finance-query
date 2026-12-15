use crate::cache::{self, Cache};
use finance_query::feeds::FeedSource;

use super::{ServiceError, ServiceResult};

/// Canonical slug identifiers accepted by the `sources` param on the `feeds`
/// GraphQL field (and, transitively, REST's `/v2/feeds` and MCP's
/// `get_feeds`), shared so all three surfaces validate against, and report
/// errors listing, the exact same set.
const FEED_SOURCE_SLUGS: &[&str] = &[
    "federal-reserve",
    "sec",
    "sec-filings",
    "marketwatch",
    "cnbc",
    "bloomberg",
    "ft",
    "nyt",
    "guardian",
    "investing",
    "bea",
    "ecb",
    "cfpb",
    "wsj",
    "fortune",
    "businesswire",
    "coindesk",
    "cointelegraph",
    "techcrunch",
    "hackernews",
    "oilprice",
    "calculated-risk",
    "scmp",
    "nikkei",
    "boe",
    "venturebeat",
    "yc",
    "economist",
    "financial-post",
    "ft-lex",
    "ritholtz",
];

fn normalize_slug(slug: &str) -> String {
    slug.trim().to_lowercase().replace(['-', '_', ' '], "")
}

/// Parse one slug into its `FeedSource`, normalizing away `-`/`_`/space so
/// `"sec-filings"`, `"sec_filings"`, and `"secfilings"` are all accepted.
fn parse_source_slug(slug: &str, form_type: Option<&str>) -> Option<FeedSource> {
    match normalize_slug(slug).as_str() {
        "federalreserve" => Some(FeedSource::FederalReserve),
        "sec" => Some(FeedSource::SecPressReleases),
        "secfilings" => Some(FeedSource::SecFilings(
            form_type.unwrap_or("10-K").to_string(),
        )),
        "marketwatch" => Some(FeedSource::MarketWatch),
        "cnbc" => Some(FeedSource::Cnbc),
        "bloomberg" => Some(FeedSource::Bloomberg),
        "ft" | "financialtimes" => Some(FeedSource::FinancialTimes),
        "nyt" | "nytbusiness" => Some(FeedSource::NytBusiness),
        "guardian" | "guardianbusiness" => Some(FeedSource::GuardianBusiness),
        "investing" | "investingcom" => Some(FeedSource::Investing),
        "bea" => Some(FeedSource::Bea),
        "ecb" => Some(FeedSource::Ecb),
        "cfpb" => Some(FeedSource::Cfpb),
        "wsj" | "wsjmarkets" => Some(FeedSource::WsjMarkets),
        "fortune" => Some(FeedSource::Fortune),
        "businesswire" => Some(FeedSource::BusinessWire),
        "coindesk" => Some(FeedSource::CoinDesk),
        "cointelegraph" => Some(FeedSource::CoinTelegraph),
        "techcrunch" => Some(FeedSource::TechCrunch),
        "hackernews" | "hn" => Some(FeedSource::HackerNews),
        "oilprice" => Some(FeedSource::OilPrice),
        "calculatedrisk" => Some(FeedSource::CalculatedRisk),
        "scmp" | "southchinamorningpost" => Some(FeedSource::Scmp),
        "nikkei" | "nikkeiasia" => Some(FeedSource::NikkeiAsia),
        "boe" | "bankofengland" => Some(FeedSource::BankOfEngland),
        "venturebeat" => Some(FeedSource::VentureBeat),
        "yc" | "ycombinator" => Some(FeedSource::YCombinator),
        "economist" | "theeconomist" => Some(FeedSource::TheEconomist),
        "financialpost" => Some(FeedSource::FinancialPost),
        "ftlex" | "lex" => Some(FeedSource::FtLex),
        "ritholtz" | "bigpicture" => Some(FeedSource::RitholtzBigPicture),
        _ => None,
    }
}

/// Whether `form` matches `^[A-Z0-9/-]{1,12}$`, the shape of an SEC form type.
fn is_form_type(form: &str) -> bool {
    (1..=12).contains(&form.len())
        && form
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'/' || b == b'-')
}

/// Parse feed-source slugs into `FeedSource`s, shared by the `feeds` GraphQL
/// field (and thus REST and MCP, both of which bridge through it).
///
/// `None`/empty → 4 built-in defaults (Fed, SEC, MarketWatch, Bloomberg).
/// Returns `Err` listing every valid slug if any requested one is unrecognized.
pub fn parse_sources(
    slugs: Option<&[String]>,
    form_type: Option<&str>,
) -> Result<Vec<FeedSource>, String> {
    if form_type.is_some()
        && !slugs.is_some_and(|s| s.iter().any(|s| normalize_slug(s) == "secfilings"))
    {
        return Err("formType only applies to the sec-filings source".to_string());
    }
    if form_type.is_some_and(|form| !is_form_type(form)) {
        return Err(
            "formType must be 1 to 12 characters of A-Z, 0-9, '/' or '-' (e.g. 10-K)".to_string(),
        );
    }

    let default_sources = || {
        vec![
            FeedSource::FederalReserve,
            FeedSource::SecPressReleases,
            FeedSource::MarketWatch,
            FeedSource::Bloomberg,
        ]
    };

    let Some(slugs) = slugs else {
        return Ok(default_sources());
    };

    let mut parsed: Vec<FeedSource> = Vec::new();
    for slug in slugs.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        match parse_source_slug(slug, form_type) {
            Some(source) if parsed.iter().any(|p| p.name() == source.name()) => {}
            Some(source) => parsed.push(source),
            None => {
                return Err(format!(
                    "Unknown feed source: '{slug}'. Valid sources: {}",
                    FEED_SOURCE_SLUGS.join(", ")
                ));
            }
        }
    }

    if parsed.is_empty() {
        Ok(default_sources())
    } else {
        Ok(parsed)
    }
}

fn feeds_key(sources: &[FeedSource]) -> String {
    let mut names: Vec<String> = sources.iter().map(FeedSource::name).collect();
    names.sort_unstable();
    Cache::key("feeds", &[&names.join(",")])
}

pub async fn get_feeds(cache: &Cache, sources: &[FeedSource]) -> ServiceResult {
    let cache_key = feeds_key(sources);
    let sources = sources.to_vec();

    cache
        .get_or_fetch(
            &cache_key,
            cache::ttl::GENERAL_NEWS,
            cache::is_market_open(),
            || async move {
                let entries = finance_query::feeds::fetch_all(sources).await?;
                serde_json::to_value(&entries).map_err(|e| Box::new(e) as ServiceError)
            },
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slugs(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn form_type_with_sec_filings_is_applied() {
        let parsed = parse_sources(Some(&slugs(&["sec-filings"])), Some("8-K")).unwrap();
        assert!(matches!(parsed.as_slice(), [FeedSource::SecFilings(f)] if f == "8-K"));
    }

    #[test]
    fn form_type_without_sec_filings_is_rejected() {
        let err = parse_sources(Some(&slugs(&["sec"])), Some("8-K")).unwrap_err();
        assert!(err.contains("sec-filings"), "{err}");
        assert!(parse_sources(None, Some("8-K")).is_err());
    }

    #[test]
    fn a_malformed_form_type_is_rejected() {
        let sec_filings = slugs(&["sec-filings"]);
        for form in ["", "10-k", "8-K&type=4", "ABCDEFGHIJKLM", "10 K"] {
            let err = parse_sources(Some(&sec_filings), Some(form)).unwrap_err();
            assert!(err.contains("formType"), "{form}: {err}");
        }
        assert!(parse_sources(Some(&sec_filings), Some("S-1/A")).is_ok());
    }

    #[test]
    fn repeated_slugs_parse_to_one_source() {
        let parsed = parse_sources(Some(&slugs(&["cnbc", "CNBC", "hn", "hackernews"])), None);
        assert_eq!(parsed.unwrap().len(), 2);
    }

    #[test]
    fn feed_keys_ignore_slug_spelling_and_order() {
        let key = |list: &[&str]| feeds_key(&parse_sources(Some(&slugs(list)), None).unwrap());
        assert_eq!(key(&["cnbc", "hn"]), key(&["hackernews", "CNBC"]));
        assert_ne!(key(&["cnbc"]), key(&["cnbc", "hn"]));
    }

    #[test]
    fn omitted_form_type_leaves_sources_unchanged() {
        assert!(parse_sources(Some(&slugs(&["sec"])), None).is_ok());
    }

    #[test]
    fn omitted_or_blank_slugs_use_the_default_sources() {
        let is_default = |sources: &[FeedSource]| {
            matches!(
                sources,
                [
                    FeedSource::FederalReserve,
                    FeedSource::SecPressReleases,
                    FeedSource::MarketWatch,
                    FeedSource::Bloomberg
                ]
            )
        };
        assert!(is_default(&parse_sources(None, None).unwrap()));
        assert!(is_default(&parse_sources(Some(&[]), None).unwrap()));
        assert!(is_default(
            &parse_sources(Some(&slugs(&["", "  "])), None).unwrap()
        ));
    }

    #[test]
    fn slug_spelling_is_normalized() {
        let parsed = parse_sources(
            Some(&slugs(&[
                " Federal-Reserve ",
                "sec_filings",
                "HN",
                "bigpicture",
            ])),
            None,
        )
        .unwrap();
        assert!(matches!(
            parsed.as_slice(),
            [
                FeedSource::FederalReserve,
                FeedSource::SecFilings(f),
                FeedSource::HackerNews,
                FeedSource::RitholtzBigPicture
            ] if f == "10-K"
        ));
    }

    #[test]
    fn unknown_slug_errors_listing_every_valid_slug() {
        let err = parse_sources(Some(&slugs(&["cnbc", "nope"])), None).unwrap_err();
        assert!(err.starts_with("Unknown feed source: 'nope'."), "{err}");
        for slug in FEED_SOURCE_SLUGS {
            assert!(err.contains(slug), "missing {slug} in {err}");
        }
    }

    #[test]
    fn every_listed_slug_parses() {
        for slug in FEED_SOURCE_SLUGS {
            assert!(parse_source_slug(slug, None).is_some(), "{slug}");
        }
    }
}

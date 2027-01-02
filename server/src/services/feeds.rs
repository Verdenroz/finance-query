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

/// Longest SEC form type accepted.
const MAX_FORM_TYPE: usize = 20;

/// `form` upper-cased, when it has the shape of an SEC form type: letters,
/// digits, spaces, `/` and `-`, as in `10-K`, `SC 13D/A` or `N-CSRS`.
fn form_type(form: &str) -> Option<String> {
    let form = form.trim().to_ascii_uppercase();
    let valid = (1..=MAX_FORM_TYPE).contains(&form.len())
        && form
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b' ' | b'/' | b'-'));
    valid.then_some(form)
}

/// Whether `slugs` include `sec-filings`, the one source `formType` applies to.
pub fn names_sec_filings(slugs: &[String]) -> bool {
    slugs.iter().any(|s| normalize_slug(s) == "secfilings")
}

/// How many publishers a feeds request reads when it names no sources.
pub const DEFAULT_FEED_SOURCES: usize = 4;

/// Parse feed-source slugs into `FeedSource`s, shared by the `feeds` GraphQL
/// field (and thus REST and MCP, both of which bridge through it).
///
/// `None` gives the 4 built-in defaults (Fed, SEC, MarketWatch, Bloomberg); a
/// list holding only blanks is refused with [`NO_SOURCES`].
/// Returns `Err` listing every valid slug if any requested one is unrecognized.
pub fn parse_sources(
    slugs: Option<&[String]>,
    form_type: Option<&str>,
) -> Result<Vec<FeedSource>, String> {
    if form_type.is_some() && !slugs.is_some_and(names_sec_filings) {
        return Err("formType only applies to the sec-filings source".to_string());
    }
    let form_type = form_type
        .map(|form| {
            self::form_type(form).ok_or_else(|| {
                format!(
                    "formType must be 1 to {MAX_FORM_TYPE} letters, digits, spaces, '/' or '-' (e.g. 10-K)"
                )
            })
        })
        .transpose()?;

    let default_sources = || {
        let sources = vec![
            FeedSource::FederalReserve,
            FeedSource::SecPressReleases,
            FeedSource::MarketWatch,
            FeedSource::Bloomberg,
        ];
        debug_assert_eq!(sources.len(), DEFAULT_FEED_SOURCES);
        sources
    };

    let Some(slugs) = slugs else {
        return Ok(default_sources());
    };

    let mut parsed: Vec<FeedSource> = Vec::new();
    for slug in slugs.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        match parse_source_slug(slug, form_type.as_deref()) {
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
        return Err(NO_SOURCES.to_string());
    }
    Ok(parsed)
}

/// The error a source list that is present but holds only blanks gets.
pub const NO_SOURCES: &str = "at least one source is required";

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
        for form in ["", "  ", "8-K&type=4", "10-K#x", &"A".repeat(21)] {
            let err = parse_sources(Some(&sec_filings), Some(form)).unwrap_err();
            assert!(err.contains("formType"), "{form}: {err}");
        }
    }

    #[test]
    fn real_edgar_form_types_are_accepted_upper_cased() {
        let sec_filings = slugs(&["sec-filings"]);
        for (form, expected) in [
            ("SC 13G", "SC 13G"),
            ("sc 13d/a", "SC 13D/A"),
            ("10-K405", "10-K405"),
            ("424B2", "424B2"),
            ("n-csrs", "N-CSRS"),
        ] {
            let parsed = parse_sources(Some(&sec_filings), Some(form)).unwrap();
            assert_eq!(
                parsed[0].name(),
                FeedSource::SecFilings(expected.into()).name()
            );
        }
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
    fn omitted_slugs_use_the_default_sources() {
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
    }

    #[test]
    fn an_empty_or_blank_source_list_is_refused() {
        for list in [slugs(&[]), slugs(&["", "  "])] {
            let err = parse_sources(Some(&list), None).unwrap_err();
            assert_eq!(err, NO_SOURCES, "{list:?}");
        }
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

//! Yahoo Finance API URLs and endpoint builders.
//!
//! Internal module for constructing Yahoo Finance API URLs.

use finance_query_base::error::{FinanceError, Result};
use finance_query_types::constants::screeners::Screener;
use std::borrow::Cow;

const HOSTS: [&str; 4] = [
    base::YAHOO_FINANCE_QUERY1,
    base::YAHOO_FINANCE_QUERY2,
    base::YAHOO_FC,
    "https://finance.yahoo.com",
];

/// Swap the Yahoo host in `url` for `origin`, leaving the URL untouched when
/// there is no origin. A host outside the known set is refused so an override
/// never lets a request fall through to live Yahoo.
pub(crate) fn resolve<'a>(origin: Option<&str>, url: &'a str) -> Result<Cow<'a, str>> {
    let Some(origin) = origin else {
        return Ok(Cow::Borrowed(url));
    };
    HOSTS
        .iter()
        .find_map(|host| url.strip_prefix(host))
        .filter(|rest| matches!(rest.chars().next(), None | Some('/' | '?')))
        .map(|rest| Cow::Owned(format!("{origin}{rest}")))
        .ok_or_else(|| {
            FinanceError::invalid_parameter(
                "endpoint",
                format!("`{url}` is not a Yahoo URL the endpoint override can serve"),
            )
        })
}

/// Percent-encode a symbol for a Yahoo URL path. `=` stays literal: forex and
/// futures symbols (`EURUSD=X`, `ES=F`) carry it, and it cannot end a segment.
pub(crate) fn encode_symbol(symbol: &str) -> Cow<'_, str> {
    use finance_query_base::support::common::encode_path_segment;
    if !symbol.contains('=') {
        return encode_path_segment(symbol);
    }
    Cow::Owned(
        symbol
            .split('=')
            .map(encode_path_segment)
            .collect::<Vec<_>>()
            .join("="),
    )
}

/// Yahoo Finance API base URLs
pub mod base {
    /// Base URL for Yahoo Finance API (query1)
    pub const YAHOO_FINANCE_QUERY1: &str = "https://query1.finance.yahoo.com";

    /// Base URL for Yahoo Finance API (query2)
    pub const YAHOO_FINANCE_QUERY2: &str = "https://query2.finance.yahoo.com";

    /// Yahoo authentication/cookie page
    pub const YAHOO_FC: &str = "https://fc.yahoo.com";
}

/// Yahoo Finance API endpoint paths
pub mod api {
    use super::base::*;
    use super::encode_symbol;

    /// Get crumb token (query1)
    pub const CRUMB_QUERY1: &str =
        const_format::concatcp!(YAHOO_FINANCE_QUERY1, "/v1/test/getcrumb");

    /// Quote summary endpoint (detailed quote data)
    pub fn quote_summary(symbol: &str) -> String {
        format!(
            "{}/v10/finance/quoteSummary/{}",
            YAHOO_FINANCE_QUERY2,
            encode_symbol(symbol)
        )
    }

    /// Batch quotes endpoint - fetch multiple symbols in one request
    pub const QUOTES: &str = const_format::concatcp!(YAHOO_FINANCE_QUERY1, "/v7/finance/quote");

    /// Historical chart data endpoint
    pub fn chart(symbol: &str) -> String {
        format!(
            "{}/v8/finance/chart/{}",
            YAHOO_FINANCE_QUERY1,
            encode_symbol(symbol)
        )
    }

    /// Search endpoint
    pub const SEARCH: &str = const_format::concatcp!(YAHOO_FINANCE_QUERY1, "/v1/finance/search");

    /// Lookup endpoint (type-filtered symbol discovery)
    pub const LOOKUP: &str = const_format::concatcp!(YAHOO_FINANCE_QUERY1, "/v1/finance/lookup");

    /// Financial timeseries endpoint (financials)
    pub fn financials(symbol: &str) -> String {
        format!(
            "{}/ws/fundamentals-timeseries/v1/finance/timeseries/{}",
            YAHOO_FINANCE_QUERY2,
            encode_symbol(symbol)
        )
    }

    /// Recommendations endpoint (similar stocks)
    pub fn recommendations(symbol: &str) -> String {
        format!(
            "{}/v6/finance/recommendationsbysymbol/{}",
            YAHOO_FINANCE_QUERY2,
            encode_symbol(symbol)
        )
    }

    /// Quote type endpoint (get quartr ID)
    pub fn quote_type(symbol: &str) -> String {
        format!(
            "{}/v1/finance/quoteType/{}",
            YAHOO_FINANCE_QUERY1,
            encode_symbol(symbol)
        )
    }

    /// Options endpoint
    pub fn options(symbol: &str) -> String {
        format!(
            "{}/v7/finance/options/{}",
            YAHOO_FINANCE_QUERY2,
            encode_symbol(symbol)
        )
    }

    /// Market hours/time endpoint
    pub const MARKET_TIME: &str =
        const_format::concatcp!(YAHOO_FINANCE_QUERY1, "/v6/finance/markettime");

    /// Currencies endpoint
    pub const CURRENCIES: &str =
        const_format::concatcp!(YAHOO_FINANCE_QUERY2, "/v1/finance/currencies");

    /// Market summary endpoint
    pub const MARKET_SUMMARY: &str =
        const_format::concatcp!(YAHOO_FINANCE_QUERY2, "/v6/finance/quote/marketSummary");

    /// Trending tickers endpoint (requires region suffix)
    pub fn trending(region: &str) -> String {
        format!(
            "{}/v1/finance/trending/{}",
            YAHOO_FINANCE_QUERY2,
            encode_symbol(region)
        )
    }

    /// Batch sparkline data endpoint
    pub const SPARK: &str = const_format::concatcp!(YAHOO_FINANCE_QUERY1, "/v7/finance/spark");
}

/// URL builders (functions that construct full URLs with query params)
pub mod builders {
    use super::Screener;
    use super::base::*;
    use finance_query_base::models::discovery::screeners::ScreenerOptions;
    use finance_query_base::support::common::encode_path_segment;

    /// Screener endpoint for predefined screeners
    pub fn screener(screener: Screener, options: &ScreenerOptions) -> String {
        format!(
            "{}/v1/finance/screener/predefined/saved?count={}&start={}&formatted=true&scrIds={}",
            YAHOO_FINANCE_QUERY1,
            options.get_count(),
            options.get_offset(),
            screener.as_scr_id()
        )
    }

    /// Custom screener endpoint (POST)
    pub fn custom_screener() -> String {
        format!(
            "{}/v1/finance/screener?formatted=true&useRecordsResponse=true&lang=en-US&region=US",
            YAHOO_FINANCE_QUERY1
        )
    }

    /// Sector details endpoint
    pub fn sector(sector_key: &str) -> String {
        format!(
            "{}/v1/finance/sectors/{}?formatted=true&withReturns=false&lang=en-US&region=US",
            YAHOO_FINANCE_QUERY1,
            encode_path_segment(sector_key)
        )
    }

    /// Industries endpoint - detailed industry data
    pub fn industry(industry_key: &str) -> String {
        format!(
            "{}/v1/finance/industries/{}?formatted=true&withReturns=false&lang=en-US&region=US",
            YAHOO_FINANCE_QUERY1,
            encode_path_segment(industry_key)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query_base::models::discovery::screeners::ScreenerOptions;

    const ORIGIN: &str = "http://127.0.0.1:9";

    #[test]
    fn no_origin_returns_every_url_unchanged() {
        let urls = [
            api::CRUMB_QUERY1.to_string(),
            api::quote_summary("AAPL"),
            api::QUOTES.to_string(),
            api::chart("AAPL"),
            api::SEARCH.to_string(),
            api::LOOKUP.to_string(),
            api::financials("AAPL"),
            api::recommendations("AAPL"),
            api::quote_type("AAPL"),
            api::options("AAPL"),
            api::MARKET_TIME.to_string(),
            api::CURRENCIES.to_string(),
            api::MARKET_SUMMARY.to_string(),
            api::trending("US"),
            api::SPARK.to_string(),
            builders::screener(Screener::DayGainers, &ScreenerOptions::default()),
            builders::custom_screener(),
            builders::sector("technology"),
            builders::industry("software"),
            base::YAHOO_FC.to_string(),
            "https://finance.yahoo.com/xhr/transcript".to_string(),
        ];
        for url in &urls {
            assert_eq!(resolve(None, url).unwrap(), url.as_str());
        }
    }

    #[test]
    fn every_known_host_swaps_to_the_origin() {
        assert_eq!(
            resolve(Some(ORIGIN), &api::chart("AAPL")).unwrap(),
            "http://127.0.0.1:9/v8/finance/chart/AAPL"
        );
        assert_eq!(
            resolve(Some(ORIGIN), &api::quote_summary("AAPL")).unwrap(),
            "http://127.0.0.1:9/v10/finance/quoteSummary/AAPL"
        );
        assert_eq!(resolve(Some(ORIGIN), base::YAHOO_FC).unwrap(), ORIGIN);
        assert_eq!(
            resolve(Some(ORIGIN), "https://finance.yahoo.com/xhr/transcript").unwrap(),
            "http://127.0.0.1:9/xhr/transcript"
        );
        assert_eq!(
            resolve(Some(ORIGIN), &builders::sector("energy")).unwrap(),
            "http://127.0.0.1:9/v1/finance/sectors/energy?formatted=true&withReturns=false&lang=en-US&region=US"
        );
    }

    #[test]
    fn symbols_in_every_market_build_the_url_yahoo_accepts() {
        let cases = [
            ("AAPL", "AAPL"),
            ("^GSPC", "%5EGSPC"),
            ("EURUSD=X", "EURUSD=X"),
            ("ES=F", "ES=F"),
            ("BRK-B", "BRK-B"),
            ("7203.T", "7203.T"),
            ("BTC-USD", "BTC-USD"),
        ];
        for (symbol, segment) in cases {
            assert_eq!(
                api::chart(symbol),
                format!("https://query1.finance.yahoo.com/v8/finance/chart/{segment}")
            );
        }
    }

    #[test]
    fn a_symbol_cannot_change_the_path_or_query() {
        let builders: [fn(&str) -> String; 9] = [
            api::chart,
            api::quote_summary,
            api::financials,
            api::recommendations,
            api::quote_type,
            api::options,
            api::trending,
            builders::sector,
            builders::industry,
        ];
        let shape = |url: String| {
            let url = reqwest::Url::parse(&url).unwrap();
            (
                url.path_segments().unwrap().count(),
                url.query().map(str::to_string),
                url.fragment().is_some(),
            )
        };
        for build in builders {
            for input in ["..", ".", "../../v7/finance/quote", "A?b=c", "A#b", "A/B"] {
                assert_eq!(shape(build(input)), shape(build("AAPL")), "{input}");
            }
        }
    }

    #[test]
    fn an_unknown_host_is_an_error() {
        assert!(resolve(Some(ORIGIN), "https://example.com/v8/finance/chart/AAPL").is_err());
    }

    #[test]
    fn no_rewrite_across_a_non_boundary() {
        assert!(resolve(Some(ORIGIN), "https://query1.finance.yahoo.com.evil/x").is_err());
        assert!(resolve(Some(ORIGIN), "https://fc.yahoo.comx").is_err());
        assert!(resolve(Some(ORIGIN), "https://finance.yahoo.com@evil.test/").is_err());
    }
}

//! Nasdaq — keyless market-wide earnings/IPO/dividend/split calendars.
//!
//! Requires the **`nasdaq`** feature flag.
//!
//! `api.nasdaq.com`'s public calendar endpoints back this adapter, the same
//! undocumented API several third-party calendar wrappers already rely on.
//! Earnings, dividends, and splits are queried per calendar day; IPOs per
//! calendar month, since Nasdaq takes no date-range parameter for any of
//! them — a `[from, to]` calendar request fans out into one request per
//! day/month in range (see `calendar` for the range-iteration and mapping
//! logic, and `client` for the browser-`User-Agent` requirement).

pub(crate) mod calendar;
pub(crate) mod client;
mod models;

use std::time::Duration;

use client::NasdaqClient;
use finance_query_base::error::Result;
use finance_query_base::support::singleton::keyless_limiter;

/// Self-imposed pacing. Nasdaq documents no quota; requests fan out per
/// day/month in a range so keep this conservative.
const NASDAQ_RATE_PER_SEC: f64 = 2.0;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

keyless_limiter!(rate = NASDAQ_RATE_PER_SEC);

/// Build a client against the live API, or the scoped endpoint's origin,
/// reusing the shared token bucket.
fn client() -> Result<NasdaqClient> {
    let origin = finance_query_base::support::keys::scoped_key("nasdaq")
        .and_then(|scoped| scoped.base_url)
        .unwrap_or_else(|| client::NASDAQ_ORIGIN.to_string());
    NasdaqClient::new(
        DEFAULT_TIMEOUT,
        shared_limiter(),
        format!("{origin}{}", client::NASDAQ_PATH),
    )
}

pub(crate) use calendar::fetch_market_calendar_response;

#[cfg(test)]
mod tests {
    #[test]
    fn default_base_is_the_live_api() {
        assert_eq!(
            format!(
                "{}{}",
                super::client::NASDAQ_ORIGIN,
                super::client::NASDAQ_PATH
            ),
            "https://api.nasdaq.com/api"
        );
    }
}

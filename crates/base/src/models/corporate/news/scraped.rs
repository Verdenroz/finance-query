//! Scraped news article model.

use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, Utc};
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// A news article
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct News {
    /// Article title
    pub title: String,

    /// Article URL
    pub link: String,

    /// News source/publisher (e.g., "Reuters", "Bloomberg")
    pub source: String,

    /// Thumbnail image URL
    pub image_url: String,

    /// Relative time when the news was published (e.g., "1 hour ago", "2 days ago")
    #[cfg_attr(
        feature = "dataframe",
        dataframe(time_exempt = "relative string such as '1 hour ago'")
    )]
    pub time: String,

    /// Publication instant in epoch seconds (UTC) resolved from `time`, `None` when `time`
    /// is not understood. A time without a zone is read as UTC as sent.
    #[cfg_attr(feature = "dataframe", dataframe(datetime = "s"))]
    pub published_at: Option<i64>,

    /// Which provider supplied this article (None = Yahoo Finance default)
    pub provider_id: Option<finance_query_types::Provider>,

    /// Sentiment score for this article's title (VADER lexicon-based).
    /// Filled only when the `sentiment` feature is enabled.
    #[cfg(feature = "sentiment")]
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[cfg_attr(feature = "dataframe", dataframe(flatten))]
    pub sentiment: Option<crate::models::sentiment::Sentiment>,
    /// Sentiment is not scored without the `sentiment` feature, so this is always `None`.
    #[cfg(not(feature = "sentiment"))]
    #[serde(skip)]
    #[cfg_attr(feature = "dataframe", dataframe(flatten))]
    pub sentiment: Option<crate::models::sentiment::Sentiment>,
}

impl News {
    /// Create a new News article
    #[doc(hidden)]
    pub fn new(
        title: String,
        link: String,
        source: String,
        image_url: String,
        time: String,
    ) -> Self {
        Self {
            title,
            link,
            source,
            image_url,
            published_at: Self::parse_published_at(&time, Utc::now()),
            time,
            provider_id: None,
            sentiment: None,
        }
    }

    /// Resolves a provider time string to epoch seconds, measuring relative forms such as
    /// `"3 hours ago"` against `now`. Returns `None` for anything unrecognised.
    #[doc(hidden)]
    pub fn parse_published_at(time: &str, now: DateTime<Utc>) -> Option<i64> {
        let time = time.trim();
        relative_time(time, now)
            .or_else(|| absolute_time(time))
            .map(|instant| instant.timestamp())
    }
}

fn relative_time(time: &str, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let text = time.to_ascii_lowercase();
    match text.as_str() {
        "just now" | "now" => return Some(now),
        "yesterday" => return Some(now - Duration::days(1)),
        _ => {}
    }
    let mut words = text.strip_suffix(" ago")?.split_whitespace();
    let first = words.next()?;
    let (amount, unit) = match first.find(|c: char| !c.is_ascii_digit()) {
        Some(split) if split > 0 => (first[..split].parse::<i64>().ok()?, &first[split..]),
        _ => {
            let amount = match first {
                "a" | "an" => 1,
                count => count.parse::<i64>().ok()?,
            };
            (amount, words.next()?)
        }
    };
    let span = match unit.trim_end_matches('s') {
        "second" | "sec" | "s" => Duration::try_seconds(amount),
        "minute" | "min" | "m" => Duration::try_minutes(amount),
        "hour" | "hr" | "h" => Duration::try_hours(amount),
        "day" | "d" => Duration::try_days(amount),
        "week" | "w" => Duration::try_weeks(amount),
        "month" | "mo" => Duration::try_days(amount.checked_mul(30)?),
        "year" | "y" => Duration::try_days(amount.checked_mul(365)?),
        _ => None,
    }?;
    if words.next().is_some() {
        return None;
    }
    now.checked_sub_signed(span)
}

fn absolute_time(time: &str) -> Option<DateTime<Utc>> {
    if let Ok(parsed) = DateTime::parse_from_rfc3339(time) {
        return Some(parsed.with_timezone(&Utc));
    }
    ["%Y-%m-%d %H:%M:%S", "%Y%m%dT%H%M%S"]
        .iter()
        .find_map(|format| NaiveDateTime::parse_from_str(time, format).ok())
        .or_else(|| {
            NaiveDate::parse_from_str(time, "%b %d, %Y")
                .ok()
                .and_then(|date| date.and_hms_opt(0, 0, 0))
        })
        .map(|naive| naive.and_utc())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-03-10T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    #[test]
    fn relative_times_resolve_against_the_given_clock() {
        let at = |text| News::parse_published_at(text, now()).unwrap();
        let ago = |span: Duration| (now() - span).timestamp();
        assert_eq!(at("1 hour ago"), ago(Duration::hours(1)));
        assert_eq!(at("14 minutes ago"), ago(Duration::minutes(14)));
        assert_eq!(at("2 days ago"), ago(Duration::days(2)));
        assert_eq!(at("a week ago"), ago(Duration::weeks(1)));
        assert_eq!(at("3 months ago"), ago(Duration::days(90)));
        assert_eq!(at("just now"), now().timestamp());
        assert_eq!(at("2h ago"), ago(Duration::hours(2)));
        assert_eq!(at("3d ago"), ago(Duration::days(3)));
        assert_eq!(at("15m ago"), ago(Duration::minutes(15)));
        assert_eq!(at("Yesterday"), ago(Duration::days(1)));
    }

    #[test]
    fn absolute_times_parse_and_unknown_text_is_none() {
        let at = |text| News::parse_published_at(text, now());
        let expected = DateTime::parse_from_rfc3339("2024-01-02T03:04:05Z")
            .unwrap()
            .timestamp();
        let day = DateTime::parse_from_rfc3339("2025-11-26T00:00:00Z")
            .unwrap()
            .timestamp();
        assert_eq!(at("2024-01-02T03:04:05Z"), Some(expected));
        assert_eq!(at("2024-01-02 03:04:05"), Some(expected));
        assert_eq!(at("20240102T030405"), Some(expected));
        assert_eq!(at("Nov 26, 2025"), Some(day));
        assert_eq!(at("Nov 6, 2025"), Some(day - 20 * 86_400));
        assert_eq!(at("soon"), None);
        assert_eq!(at("5 fortnights ago"), None);
        assert_eq!(at("2 hours ago today"), None);
        assert_eq!(at(""), None);
    }
}

//! Scraped news article model.

use chrono::{DateTime, Duration, NaiveDateTime, Utc};
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// A news article
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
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
    pub img: String,

    /// Relative time when the news was published (e.g., "1 hour ago", "2 days ago")
    #[cfg_attr(
        feature = "dataframe",
        dataframe(time_exempt = "relative string such as '1 hour ago'")
    )]
    pub time: String,

    /// Publication instant resolved from `time`, `None` when `time` is not understood
    #[cfg_attr(feature = "dataframe", dataframe(datetime))]
    pub published_at: Option<DateTime<Utc>>,

    /// Which provider supplied this article (None = Yahoo Finance default)
    pub provider_id: Option<finance_query_types::Provider>,

    /// Sentiment score for this article's title (VADER lexicon-based).
    /// Only present when the `sentiment` feature is enabled.
    #[cfg(feature = "sentiment")]
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[cfg_attr(feature = "dataframe", dataframe(flatten))]
    pub sentiment: Option<crate::models::sentiment::Sentiment>,
}

impl News {
    /// Create a new News article
    #[doc(hidden)]
    pub fn new(title: String, link: String, source: String, img: String, time: String) -> Self {
        Self {
            title,
            link,
            source,
            img,
            published_at: Self::parse_published_at(&time, Utc::now()),
            time,
            provider_id: None,
            #[cfg(feature = "sentiment")]
            sentiment: None,
        }
    }

    /// Resolves a provider time string to an instant, measuring relative forms such as
    /// `"3 hours ago"` against `now`. Returns `None` for anything unrecognised.
    pub fn parse_published_at(time: &str, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        let time = time.trim();
        relative_time(time, now).or_else(|| absolute_time(time))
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
    let amount = match words.next()? {
        "a" | "an" => 1,
        count => count.parse::<i64>().ok()?,
    };
    let span = match words.next()?.trim_end_matches('s') {
        "second" | "sec" => Duration::try_seconds(amount),
        "minute" | "min" => Duration::try_minutes(amount),
        "hour" | "hr" => Duration::try_hours(amount),
        "day" => Duration::try_days(amount),
        "week" => Duration::try_weeks(amount),
        "month" => Duration::try_days(amount.checked_mul(30)?),
        "year" => Duration::try_days(amount.checked_mul(365)?),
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
        assert_eq!(at("1 hour ago"), now() - Duration::hours(1));
        assert_eq!(at("14 minutes ago"), now() - Duration::minutes(14));
        assert_eq!(at("2 days ago"), now() - Duration::days(2));
        assert_eq!(at("a week ago"), now() - Duration::weeks(1));
        assert_eq!(at("3 months ago"), now() - Duration::days(90));
        assert_eq!(at("just now"), now());
        assert_eq!(at("Yesterday"), now() - Duration::days(1));
    }

    #[test]
    fn absolute_times_parse_and_unknown_text_is_none() {
        let at = |text| News::parse_published_at(text, now());
        let expected = DateTime::parse_from_rfc3339("2024-01-02T03:04:05Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(at("2024-01-02T03:04:05Z"), Some(expected));
        assert_eq!(at("2024-01-02 03:04:05"), Some(expected));
        assert_eq!(at("20240102T030405"), Some(expected));
        assert_eq!(at("soon"), None);
        assert_eq!(at("5 fortnights ago"), None);
        assert_eq!(at("2 hours ago today"), None);
        assert_eq!(at(""), None);
    }
}

//! Scraped news article model.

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
    pub fn new(title: String, link: String, source: String, img: String, time: String) -> Self {
        Self {
            title,
            link,
            source,
            img,
            time,
            provider_id: None,
            sentiment: None,
        }
    }
}

//! Search News Model
//!
//! Represents news articles from search results

use super::thumbnail::NewsThumbnail;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};
use std::ops::Deref;

/// A collection of search news with DataFrame support.
///
/// This wrapper allows `search_results.news.to_dataframe()` syntax while still
/// acting like a `Vec<SearchNews>` for iteration, indexing, etc.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(transparent)]
#[non_exhaustive]
pub struct SearchNewsList(pub Vec<SearchNews>);

impl Deref for SearchNewsList {
    type Target = Vec<SearchNews>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl IntoIterator for SearchNewsList {
    type Item = SearchNews;
    type IntoIter = std::vec::IntoIter<SearchNews>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl<'a> IntoIterator for &'a SearchNewsList {
    type Item = &'a SearchNews;
    type IntoIter = std::slice::Iter<'a, SearchNews>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

#[cfg(feature = "dataframe")]
impl SearchNewsList {
    /// Converts the news to a polars DataFrame.
    pub fn to_dataframe(&self) -> ::polars::prelude::PolarsResult<::polars::prelude::DataFrame> {
        SearchNews::vec_to_dataframe(&self.0)
    }
}

#[cfg(feature = "dataframe")]
impl crate::ToDataFrame for SearchNewsList {
    fn to_dataframe(&self) -> ::polars::prelude::PolarsResult<::polars::prelude::DataFrame> {
        Self::to_dataframe(self)
    }

    fn to_nested_dataframe(&self) -> ::polars::prelude::PolarsResult<::polars::prelude::DataFrame> {
        SearchNews::vec_to_nested_dataframe(&self.0)
    }

    fn vec_to_dataframe(
        items: &[Self],
    ) -> ::polars::prelude::PolarsResult<::polars::prelude::DataFrame> {
        crate::__dataframe::stack_rows(SearchNews::vec_to_dataframe(&[]), items, Self::to_dataframe)
    }

    fn vec_to_nested_dataframe(
        items: &[Self],
    ) -> ::polars::prelude::PolarsResult<::polars::prelude::DataFrame> {
        crate::__dataframe::stack_rows(
            SearchNews::vec_to_nested_dataframe(&[]),
            items,
            Self::to_nested_dataframe,
        )
    }
}

/// A news result from search
///
/// When the `dataframe` feature is enabled, scalar fields can be converted
/// to a DataFrame. `related_tickers` becomes a `List(String)` column; the thumbnail is reached with
/// `thumbnail_dataframe()`.
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
#[serde(rename_all = "camelCase")]
pub struct SearchNews {
    /// Unique news article identifier
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uuid: Option<String>,
    /// Article title
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Publisher name
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    /// Article URL
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// Publication timestamp (Unix epoch seconds)
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "dataframe", dataframe(datetime = "s"))]
    pub provider_publish_time: Option<i64>,
    /// Article type (STORY, VIDEO, etc.)
    #[serde(rename = "type")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub news_type: Option<String>,
    /// Article thumbnail image
    #[cfg_attr(feature = "dataframe", dataframe(nested))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<NewsThumbnail>,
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
    /// Related stock symbols (a `List(String)` column in the DataFrame)
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "dataframe", dataframe(list))]
    pub related_tickers: Option<Vec<String>>,
}

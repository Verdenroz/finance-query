//! GraphQL type for RSS/Atom feed entries.

use async_graphql::SimpleObject;
use finance_query::feeds::FeedEntry;
use serde::Deserialize;

/// A single entry from an RSS/Atom feed.
#[derive(SimpleObject, Deserialize, Debug, Clone)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase")]
pub struct GqlFeedEntry {
    pub title: String,
    pub link: String,
    pub published_at: Option<i64>,
    pub summary: Option<String>,
    pub source: String,
}

impl From<FeedEntry> for GqlFeedEntry {
    fn from(e: FeedEntry) -> Self {
        Self {
            title: e.title,
            link: e.link,
            published_at: e.published_at,
            summary: e.summary,
            source: e.source,
        }
    }
}

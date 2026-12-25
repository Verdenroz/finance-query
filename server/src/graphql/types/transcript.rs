//! GraphQL types for earnings call transcripts.

use crate::graphql::pagination::{self, Page};
use async_graphql::{ComplexObject, Result, SimpleObject};
use serde::Deserialize;

/// A call transcript. `paragraphs` is a paginated connection because a full
/// call's `text` can be tens of thousands of tokens.
#[derive(SimpleObject, Deserialize, Debug, Clone, Default)]
#[graphql(rename_fields = "camelCase", complex)]
#[serde(rename_all = "camelCase", default)]
pub struct GqlEarningsTranscript {
    pub symbol: Option<String>,
    pub quarter: Option<String>,
    pub year: Option<i32>,
    pub date: Option<String>,
    pub title: Option<String>,
    pub url: Option<String>,
    pub text: String,
    #[graphql(skip)]
    pub paragraphs: Vec<GqlTranscriptParagraph>,
}

#[ComplexObject(rename_fields = "camelCase")]
impl GqlEarningsTranscript {
    /// Paragraphs in speaking order, with the speaker's name and start time.
    async fn paragraphs(
        &self,
        #[graphql(desc = "Max paragraphs to return; omitted = every paragraph in one page")]
        first: Option<i32>,
        #[graphql(desc = "Opaque continuation cursor from a previous page's endCursor")]
        after: Option<String>,
    ) -> Result<Page<GqlTranscriptParagraph>> {
        pagination::paginate(&self.paragraphs, first, after).await
    }
}

#[derive(SimpleObject, Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct GqlTranscriptParagraph {
    pub speaker: Option<String>,
    pub role: Option<String>,
    pub company: Option<String>,
    pub start: Option<f64>,
    pub end: Option<f64>,
    pub text: String,
}

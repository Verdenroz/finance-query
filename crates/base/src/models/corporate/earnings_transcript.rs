//! Earnings-call transcript, provider-neutral shape.
//!
//! Served through the [`Capability::CORPORATE`](finance_query_types::Capability::CORPORATE)
//! route and by `finance::yahoo_transcript`. Every provider maps into this
//! flat shape; paragraphs are present only when the provider reports them.

use chrono::NaiveDate;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// One earnings call transcript.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct EarningsTranscript {
    /// Ticker symbol.
    pub symbol: Option<String>,
    /// Fiscal quarter.
    pub quarter: Option<crate::FiscalQuarter>,
    /// Fiscal year.
    pub year: Option<i32>,
    /// Call date, when the provider reports one.
    #[serde(default, deserialize_with = "crate::kit::common::dates::lenient_date")]
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    pub date: Option<NaiveDate>,
    /// Title of the call (e.g. "Q4 2025"), when the provider reports one.
    #[serde(default)]
    pub title: Option<String>,
    /// Public page of the call, when the provider has one.
    #[serde(default)]
    pub url: Option<String>,
    /// Full transcript text.
    pub text: String,
    /// Paragraphs in speaking order. Empty when the provider returns only the full text.
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(nested))]
    pub paragraphs: Vec<TranscriptParagraph>,
}

impl EarningsTranscript {
    /// Populate per-paragraph sentiment scores in place (VADER lexicon-based).
    ///
    /// Only available when the `sentiment` feature is enabled.
    #[cfg(feature = "sentiment")]
    #[doc(hidden)]
    pub fn score_sentiment(&mut self) {
        for p in self.paragraphs.iter_mut() {
            p.sentiment = Some(crate::models::sentiment::analyze(&p.text));
        }
    }

    /// Aggregate sentiment across the whole call, weighted by paragraph length.
    ///
    /// Returns a neutral, zero-confidence score when there are no paragraphs.
    /// Only available when the `sentiment` feature is enabled.
    #[cfg(feature = "sentiment")]
    pub fn overall_sentiment(&self) -> crate::models::sentiment::Sentiment {
        let texts: Vec<&str> = self.paragraphs.iter().map(|p| p.text.as_str()).collect();
        crate::models::sentiment::aggregate_weighted(&texts)
            .unwrap_or_else(crate::models::sentiment::Sentiment::neutral)
    }
}

/// A stretch of a call spoken by one speaker.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct TranscriptParagraph {
    /// Speaker name.
    pub speaker: Option<String>,
    /// Speaker role or title.
    pub role: Option<String>,
    /// Company the speaker represents.
    pub company: Option<String>,
    /// Start time in seconds from the start of the call, when the provider reports it.
    pub start: Option<f64>,
    /// End time in seconds from the start of the call, when the provider reports it.
    pub end: Option<f64>,
    /// Spoken text.
    pub text: String,
    /// Sentiment score for this paragraph (VADER lexicon-based).
    /// Filled only when the `sentiment` feature is enabled.
    #[cfg(feature = "sentiment")]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "dataframe", dataframe(flatten))]
    pub sentiment: Option<crate::models::sentiment::Sentiment>,
    /// Sentiment is not scored without the `sentiment` feature, so this is always `None`.
    #[cfg(not(feature = "sentiment"))]
    #[serde(skip)]
    #[cfg_attr(feature = "dataframe", dataframe(flatten))]
    pub sentiment: Option<crate::models::sentiment::Sentiment>,
}

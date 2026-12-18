//! Sentiment score types

use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// Standard VADER decision threshold on the compound score.
const THRESHOLD: f64 = 0.05;

/// Directional sentiment classification for a piece of text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum SentimentLabel {
    /// Net positive tone (`compound >= 0.05`).
    Bullish,
    /// Tone within the neutral band (`-0.05 < compound < 0.05`).
    Neutral,
    /// Net negative tone (`compound <= -0.05`).
    Bearish,
}

impl SentimentLabel {
    /// Human-readable label.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Bullish => "Bullish",
            Self::Neutral => "Neutral",
            Self::Bearish => "Bearish",
        }
    }
}

impl std::fmt::Display for SentimentLabel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

finance_query_types::impl_frame_enum!(SentimentLabel {
    Bullish => "bullish",
    Neutral => "neutral",
    Bearish => "bearish",
});

/// Sentiment score for a news article or transcript segment.
///
/// Only present when the `sentiment` feature is enabled.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct Sentiment {
    /// Directional classification.
    pub label: SentimentLabel,
    /// Compound score: -1.0 (most bearish) to +1.0 (most bullish).
    pub score: f64,
    /// Confidence: 0.0 to 1.0 (magnitude of the compound score).
    pub confidence: f64,
}

impl Sentiment {
    /// Build a [`Sentiment`] from a VADER compound score in `[-1.0, 1.0]`.
    pub fn from_compound(score: f64) -> Self {
        let label = if score >= THRESHOLD {
            SentimentLabel::Bullish
        } else if score <= -THRESHOLD {
            SentimentLabel::Bearish
        } else {
            SentimentLabel::Neutral
        };
        Self {
            label,
            score,
            confidence: score.abs().clamp(0.0, 1.0),
        }
    }

    /// A neutral, zero-confidence score (used as the empty aggregate).
    pub fn neutral() -> Self {
        Self {
            label: SentimentLabel::Neutral,
            score: 0.0,
            confidence: 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_compound_thresholds() {
        assert_eq!(
            Sentiment::from_compound(0.05).label,
            SentimentLabel::Bullish
        );
        assert_eq!(
            Sentiment::from_compound(-0.05).label,
            SentimentLabel::Bearish
        );
        assert_eq!(Sentiment::from_compound(0.0).label, SentimentLabel::Neutral);
        assert_eq!(
            Sentiment::from_compound(0.04).label,
            SentimentLabel::Neutral
        );
    }

    #[test]
    fn confidence_is_magnitude() {
        assert!((Sentiment::from_compound(-0.8).confidence - 0.8).abs() < 1e-9);
    }
}

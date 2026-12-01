//! Offline lexicon-based sentiment scoring (VADER)

use super::score::Sentiment;
use std::sync::OnceLock;
use vader_sentiment::SentimentIntensityAnalyzer;

/// Single shared analyzer — `new()` rebinds the lexicon refs, so reuse it.
fn analyzer() -> &'static SentimentIntensityAnalyzer<'static> {
    static ANALYZER: OnceLock<SentimentIntensityAnalyzer<'static>> = OnceLock::new();
    ANALYZER.get_or_init(SentimentIntensityAnalyzer::new)
}

/// Score a single piece of text.
///
/// Lexicon lookup is O(tokens) — typically well under a millisecond per
/// headline. Empty/whitespace text scores [`Sentiment::neutral`].
pub fn analyze(text: &str) -> Sentiment {
    if text.trim().is_empty() {
        return Sentiment::neutral();
    }
    let scores = analyzer().polarity_scores(text);
    let compound = scores.get("compound").copied().unwrap_or(0.0);
    Sentiment::from_compound(compound)
}

/// Aggregate compound scores into a single [`Sentiment`] (simple mean).
///
/// Returns `None` when there is nothing to aggregate.
#[doc(hidden)]
pub fn aggregate(scores: &[f64]) -> Option<Sentiment> {
    if scores.is_empty() {
        return None;
    }
    let mean = scores.iter().sum::<f64>() / scores.len() as f64;
    Some(Sentiment::from_compound(mean))
}

/// Aggregate texts weighted by length (longer segments count more).
///
/// Used for transcript-level scoring where paragraphs differ widely in length.
#[doc(hidden)]
pub fn aggregate_weighted(texts: &[&str]) -> Option<Sentiment> {
    let mut weighted_sum = 0.0;
    let mut total_weight = 0.0;
    for text in texts {
        let weight = text.trim().len() as f64;
        if weight == 0.0 {
            continue;
        }
        weighted_sum += analyze(text).score * weight;
        total_weight += weight;
    }
    if total_weight == 0.0 {
        return None;
    }
    Some(Sentiment::from_compound(weighted_sum / total_weight))
}

#[cfg(test)]
mod tests {
    use super::super::score::SentimentLabel;
    use super::*;

    #[test]
    fn bullish_headline() {
        let s = analyze("Apple stock surges to record high on blockbuster earnings");
        assert_eq!(s.label, SentimentLabel::Bullish);
        assert!(s.score > 0.0);
    }

    #[test]
    fn bearish_headline() {
        let s = analyze("Recession fears mount as inflation disappoints investors");
        assert_eq!(s.label, SentimentLabel::Bearish);
        assert!(s.score < 0.0);
    }

    #[test]
    fn neutral_empty() {
        let s = analyze("   ");
        assert_eq!(s.label, SentimentLabel::Neutral);
        assert_eq!(s.score, 0.0);
        assert_eq!(s.confidence, 0.0);
    }

    #[test]
    fn aggregate_mean() {
        let agg = aggregate(&[0.8, 0.6, -0.2]).unwrap();
        assert!((agg.score - 0.4).abs() < 1e-9);
        assert_eq!(agg.label, SentimentLabel::Bullish);
        assert!(aggregate(&[]).is_none());
    }
}

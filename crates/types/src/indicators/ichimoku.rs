//! Ichimoku Cloud indicator.

use std::collections::VecDeque;

use super::{IndicatorError, Result, ensure_period};
use serde::{Deserialize, Serialize};

/// Result of Ichimoku Cloud calculation
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct IchimokuResult {
    /// Conversion Line (Tenkan-sen)
    pub conversion_line: Vec<Option<f64>>,
    /// Base Line (Kijun-sen)
    pub base_line: Vec<Option<f64>>,
    /// Leading Span A (Senkou Span A): the value computed at bar `i` is stored
    /// at index `i + displacement`
    pub leading_span_a: Vec<Option<f64>>,
    /// Leading Span B (Senkou Span B): the value computed at bar `i` is stored
    /// at index `i + displacement`
    pub leading_span_b: Vec<Option<f64>>,
    /// Lagging Span (Chikou Span): index `j` holds `close[j + lagging]`, so the
    /// last `lagging` slots are `None`
    pub lagging_span: Vec<Option<f64>>,
}

/// Calculate Ichimoku Cloud.
///
/// Returns all five Ichimoku lines. The conventional parameters are
/// (9, 26, 52, 26, 26).
///
/// A leading span value computed at bar `i` is stored at index
/// `i + displacement`. TradingView plots it at `i + displacement - 1`, so its
/// default of 26 matches `displacement = 25` here.
///
/// # Arguments
///
/// * `highs` - High prices
/// * `lows` - Low prices
/// * `closes` - Close prices
/// * `conversion` - Conversion line (Tenkan-sen) period (default: 9)
/// * `base` - Base line (Kijun-sen) period (default: 26)
/// * `span_b` - Leading Span B (Senkou Span B) period (default: 52)
/// * `lagging` - Lagging span (Chikou Span) back-displacement in bars (default: 26)
/// * `displacement` - Cloud forward displacement in bars (default: 26)
///
/// # Example
///
/// ```
/// use finance_query::indicators::ichimoku;
///
/// let highs = vec![10.0; 100];
/// let lows = vec![8.0; 100];
/// let closes = vec![9.0; 100];
/// let result = ichimoku(&highs, &lows, &closes, 9, 26, 52, 26, 26).unwrap();
/// ```
#[inline]
#[allow(clippy::too_many_arguments)]
pub fn ichimoku(
    highs: &[f64],
    lows: &[f64],
    closes: &[f64],
    conversion: usize,
    base: usize,
    span_b: usize,
    lagging: usize,
    displacement: usize,
) -> Result<IchimokuResult> {
    ensure_period("conversion", conversion)?;
    ensure_period("base", base)?;
    ensure_period("span_b", span_b)?;
    ensure_period("lagging", lagging)?;
    ensure_period("displacement", displacement)?;
    let len = highs.len();
    if lows.len() != len || closes.len() != len {
        return Err(IndicatorError::LengthMismatch);
    }
    let span_b_period = span_b;
    let need = span_b_period.max(lagging);
    if len < need {
        return Err(IndicatorError::InsufficientData { need, got: len });
    }

    let mut conversion_line = vec![None; len];
    let mut base_line = vec![None; len];
    let mut leading_span_a = vec![None; len];
    let mut leading_span_b = vec![None; len];
    let mut lagging_span = vec![None; len];

    // Single pass with 6 inline deques, which loads highs[i]/lows[i] once per iteration.
    let conv_off = conversion - 1;
    let base_off = base - 1;
    let span_b_off = span_b_period - 1;
    let mut conv_max: VecDeque<usize> = VecDeque::new();
    let mut conv_min: VecDeque<usize> = VecDeque::new();
    let mut base_max: VecDeque<usize> = VecDeque::new();
    let mut base_min: VecDeque<usize> = VecDeque::new();
    let mut sb_max: VecDeque<usize> = VecDeque::new();
    let mut sb_min: VecDeque<usize> = VecDeque::new();

    for i in 0..len {
        let hi = highs[i];
        let lo = lows[i];

        // Evict fronts
        while conv_max.front().is_some_and(|&j| i - j >= conversion) {
            conv_max.pop_front();
        }
        while conv_min.front().is_some_and(|&j| i - j >= conversion) {
            conv_min.pop_front();
        }
        while base_max.front().is_some_and(|&j| i - j >= base) {
            base_max.pop_front();
        }
        while base_min.front().is_some_and(|&j| i - j >= base) {
            base_min.pop_front();
        }
        while sb_max.front().is_some_and(|&j| i - j >= span_b_period) {
            sb_max.pop_front();
        }
        while sb_min.front().is_some_and(|&j| i - j >= span_b_period) {
            sb_min.pop_front();
        }

        // Maintain monotonic backs
        while conv_max.back().is_some_and(|&j| highs[j] <= hi) {
            conv_max.pop_back();
        }
        while conv_min.back().is_some_and(|&j| lows[j] >= lo) {
            conv_min.pop_back();
        }
        while base_max.back().is_some_and(|&j| highs[j] <= hi) {
            base_max.pop_back();
        }
        while base_min.back().is_some_and(|&j| lows[j] >= lo) {
            base_min.pop_back();
        }
        while sb_max.back().is_some_and(|&j| highs[j] <= hi) {
            sb_max.pop_back();
        }
        while sb_min.back().is_some_and(|&j| lows[j] >= lo) {
            sb_min.pop_back();
        }

        conv_max.push_back(i);
        conv_min.push_back(i);
        base_max.push_back(i);
        base_min.push_back(i);
        sb_max.push_back(i);
        sb_min.push_back(i);

        let conv_val = if i >= conv_off {
            let cv = (highs[*conv_max.front().unwrap()] + lows[*conv_min.front().unwrap()]) / 2.0;
            conversion_line[i] = Some(cv);
            Some(cv)
        } else {
            None
        };

        if i >= base_off {
            let bv = (highs[*base_max.front().unwrap()] + lows[*base_min.front().unwrap()]) / 2.0;
            base_line[i] = Some(bv);
            if let Some(cv) = conv_val
                && let Some(lead) = leading_span_a.get_mut(i.saturating_add(displacement))
            {
                *lead = Some((cv + bv) / 2.0);
            }
        }

        if i >= span_b_off
            && let Some(lead) = leading_span_b.get_mut(i.saturating_add(displacement))
        {
            let bv = (highs[*sb_max.front().unwrap()] + lows[*sb_min.front().unwrap()]) / 2.0;
            *lead = Some(bv);
        }

        if i >= lagging {
            lagging_span[i - lagging] = Some(closes[i]);
        }
    }

    Ok(IchimokuResult {
        conversion_line,
        base_line,
        leading_span_a,
        leading_span_b,
        lagging_span,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ichimoku_defaults() {
        let highs = vec![10.0; 100];
        let lows = vec![8.0; 100];
        let closes = vec![9.0; 100];
        let result = ichimoku(&highs, &lows, &closes, 9, 26, 52, 26, 26).unwrap();

        assert_eq!(result.conversion_line.len(), 100);
        assert!(result.conversion_line[8].is_some());
        assert!(result.base_line[25].is_some());
        assert!(result.leading_span_a[51].is_some()); // 25 + 26
        assert!(result.leading_span_b[77].is_some()); // 51 + 26
        assert!(result.lagging_span[0].is_some()); // 26 - 26
    }

    #[test]
    fn test_ichimoku_custom_periods() {
        let highs = vec![10.0; 100];
        let lows = vec![8.0; 100];
        let closes = vec![9.0; 100];
        // Custom: conversion=5, base=13, lagging=13, displacement=13
        let result = ichimoku(&highs, &lows, &closes, 5, 13, 26, 13, 13).unwrap();
        assert!(result.conversion_line[4].is_some());
        assert!(result.base_line[12].is_some());
    }

    #[test]
    fn test_ichimoku_custom_produces_different_output() {
        let highs: Vec<f64> = (1..=100).map(|i| i as f64 + 1.0).collect();
        let lows: Vec<f64> = (1..=100).map(|i| i as f64 - 1.0).collect();
        let closes: Vec<f64> = (1..=100).map(|i| i as f64).collect();
        let default = ichimoku(&highs, &lows, &closes, 9, 26, 52, 26, 26).unwrap();
        let custom = ichimoku(&highs, &lows, &closes, 5, 13, 26, 13, 13).unwrap();
        let idx = 30;
        assert!(default.conversion_line[idx].is_some());
        assert!(custom.conversion_line[idx].is_some());
        assert_ne!(default.conversion_line[idx], custom.conversion_line[idx]);
    }

    #[test]
    fn usize_max_periods_do_not_overflow() {
        const BARS: [f64; 30] = [1.0; 30];
        let result = ichimoku(&BARS, &BARS, &BARS, usize::MAX, 3, 3, 3, usize::MAX).unwrap();
        assert!(result.conversion_line.iter().all(Option::is_none));
        assert!(result.leading_span_a.iter().all(Option::is_none));
        assert!(result.leading_span_b.iter().all(Option::is_none));
    }
}

//! Elder Ray Index indicator.

use super::{IndicatorError, Result, ema::ema_raw};
use serde::{Deserialize, Serialize};

/// Result of the Elder Ray Index calculation
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct ElderRayResult {
    /// Bull Power
    pub bull_power: Vec<Option<f64>>,
    /// Bear Power
    pub bear_power: Vec<Option<f64>>,
}

/// Calculate the Elder Ray Index: bull power and bear power.
///
/// Bull Power = High - EMA(period)
/// Bear Power = Low - EMA(period)
///
/// # Arguments
///
/// * `highs` - High prices
/// * `lows` - Low prices
/// * `closes` - Close prices
/// * `period` - EMA period (default: 13)
///
/// # Example
///
/// ```
/// use finance_query::indicators::elder_ray;
///
/// let highs = vec![10.0; 20];
/// let lows = vec![8.0; 20];
/// let closes = vec![9.0; 20];
/// let result = elder_ray(&highs, &lows, &closes, 13).unwrap();
/// ```
pub fn elder_ray(
    highs: &[f64],
    lows: &[f64],
    closes: &[f64],
    period: usize,
) -> Result<ElderRayResult> {
    if period == 0 {
        return Err(IndicatorError::InvalidPeriod(
            "Period must be greater than 0".to_string(),
        ));
    }
    let len = highs.len();
    if lows.len() != len || closes.len() != len {
        return Err(IndicatorError::LengthMismatch);
    }
    if len < period {
        return Err(IndicatorError::InsufficientData {
            need: period,
            got: len,
        });
    }

    let ema_vals = ema_raw(closes, period); // len = N - (period-1), index k → orig k+(period-1)
    let off = period - 1;

    let mut bull_power = vec![None; len];
    let mut bear_power = vec![None; len];

    for (k, &ev) in ema_vals.iter().enumerate() {
        let i = k + off;
        bull_power[i] = Some(highs[i] - ev);
        bear_power[i] = Some(lows[i] - ev);
    }

    Ok(ElderRayResult {
        bull_power,
        bear_power,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_elder_ray_default_period() {
        let highs = vec![10.0; 20];
        let lows = vec![8.0; 20];
        let closes = vec![9.0; 20];
        let result = elder_ray(&highs, &lows, &closes, 13).unwrap();

        assert_eq!(result.bull_power.len(), 20);
        assert!(result.bull_power[11].is_none());
        assert!(result.bull_power[12].is_some());
    }

    #[test]
    fn test_elder_ray_custom_period() {
        let highs = vec![10.0; 20];
        let lows = vec![8.0; 20];
        let closes = vec![9.0; 20];
        let result = elder_ray(&highs, &lows, &closes, 5).unwrap();

        assert_eq!(result.bull_power.len(), 20);
        assert!(result.bull_power[3].is_none());
        assert!(result.bull_power[4].is_some());
    }

    #[test]
    fn test_elder_ray_custom_produces_different_output() {
        let highs: Vec<f64> = (1..=30).map(|i| i as f64 + 1.0).collect();
        let lows: Vec<f64> = (1..=30).map(|i| i as f64 - 1.0).collect();
        let closes: Vec<f64> = (1..=30).map(|i| i as f64).collect();
        let default = elder_ray(&highs, &lows, &closes, 13).unwrap();
        let custom = elder_ray(&highs, &lows, &closes, 5).unwrap();
        let idx = 14;
        assert!(default.bull_power[idx].is_some());
        assert!(custom.bull_power[idx].is_some());
        assert_ne!(default.bull_power[idx], custom.bull_power[idx]);
    }
}

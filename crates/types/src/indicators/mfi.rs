//! Money Flow Index (MFI) indicator.

use super::{IndicatorError, Result, ensure_period};

/// Two typical prices within this fraction of their combined magnitude are a
/// tie, matching TA-Lib: dividing by 3 can split prices that are equal in
/// decimal by one bit.
const TIE_TOLERANCE: f64 = 1e-14;

/// Calculate Money Flow Index (MFI).
///
/// Volume-weighted RSI. Returns value between 0-100.
///
/// A bar whose typical price equals the previous bar's, to within 1e-14 of
/// their combined magnitude, adds no flow. A window
/// with no negative flow, including a window with no flow at all, reads 100.
/// The first value is at index `period`.
///
/// # Arguments
///
/// * `highs` - High prices
/// * `lows` - Low prices
/// * `closes` - Close prices
/// * `volumes` - Volume data
/// * `period` - Number of periods
///
/// # Example
///
/// ```
/// use finance_query::indicators::mfi;
///
/// let highs = vec![10.0, 11.0, 12.0, 11.0, 10.0];
/// let lows = vec![8.0, 9.0, 10.0, 9.0, 8.0];
/// let closes = vec![9.0, 10.0, 11.0, 10.0, 9.0];
/// let volumes = vec![100.0, 200.0, 150.0, 100.0, 50.0];
/// let result = mfi(&highs, &lows, &closes, &volumes, 3).unwrap();
/// ```
pub fn mfi(
    highs: &[f64],
    lows: &[f64],
    closes: &[f64],
    volumes: &[f64],
    period: usize,
) -> Result<Vec<Option<f64>>> {
    ensure_period("period", period)?;
    let len = highs.len();
    if lows.len() != len || closes.len() != len || volumes.len() != len {
        return Err(IndicatorError::LengthMismatch);
    }
    if len < period + 1 {
        return Err(IndicatorError::InsufficientData {
            need: period + 1,
            got: len,
        });
    }

    let typical_prices: Vec<f64> = highs
        .iter()
        .zip(lows)
        .zip(closes)
        .map(|((h, l), c)| (h + l + c) / 3.0)
        .collect();

    let flows = || {
        typical_prices.windows(2).zip(&volumes[1..]).map(|(w, &v)| {
            let tie = (w[1] - w[0]).abs() <= TIE_TOLERANCE * (w[1].abs() + w[0].abs());
            (!tie && w[1] > w[0], !tie && w[1] < w[0], w[1] * v)
        })
    };

    let mut result = vec![None; len];

    let mut positive_flow = 0.0;
    let mut negative_flow = 0.0;
    let mut up_bars = 0usize;
    let mut down_bars = 0usize;

    for (up, down, raw) in flows().take(period) {
        if up {
            positive_flow += raw;
            up_bars += 1;
        } else if down {
            negative_flow += raw;
            down_bars += 1;
        }
    }
    result[period] = Some(money_flow_index(positive_flow, negative_flow));

    for ((out, (old_up, old_down, old_raw)), (up, down, raw)) in result[period + 1..]
        .iter_mut()
        .zip(flows())
        .zip(flows().skip(period))
    {
        // A sum emptied by subtraction keeps rounding residue that can flip its sign.
        if old_up {
            up_bars -= 1;
            positive_flow = if up_bars == 0 {
                0.0
            } else {
                positive_flow - old_raw
            };
        } else if old_down {
            down_bars -= 1;
            negative_flow = if down_bars == 0 {
                0.0
            } else {
                negative_flow - old_raw
            };
        }

        if up {
            positive_flow += raw;
            up_bars += 1;
        } else if down {
            negative_flow += raw;
            down_bars += 1;
        }

        *out = Some(money_flow_index(positive_flow, negative_flow));
    }

    Ok(result)
}

fn money_flow_index(positive_flow: f64, negative_flow: f64) -> f64 {
    if negative_flow == 0.0 {
        100.0
    } else {
        let money_ratio = positive_flow / negative_flow;
        100.0 - (100.0 / (1.0 + money_ratio))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mfi() {
        let highs = vec![10.0, 11.0, 12.0, 11.0, 10.0];
        let lows = vec![8.0, 9.0, 10.0, 9.0, 8.0];
        let closes = vec![9.0, 10.0, 11.0, 10.0, 9.0];
        let volumes = vec![100.0, 200.0, 150.0, 100.0, 50.0];
        let result = mfi(&highs, &lows, &closes, &volumes, 3).unwrap();

        assert_eq!(result.len(), 5);
        assert!(result[2].is_none());
        assert!(result[3].is_some());
    }

    #[test]
    fn flat_window_after_flows_reads_100() {
        let prices = [11.0, 10.18, 9.72, 9.86, 10.0, 10.0, 10.0, 10.0];
        let volumes = [
            5508.0, 1790.0, 5597.0, 2666.0, 1845.0, 5679.0, 3439.0, 5084.0,
        ];

        let result = mfi(&prices, &prices, &prices, &volumes, 3).unwrap();

        assert_eq!(result[7], Some(100.0));
        assert!(result.iter().flatten().all(|v| (0.0..=100.0).contains(v)));
    }

    #[test]
    fn tied_typical_prices_add_no_flow() {
        let (h, l, c) = ([9.95, 9.97, 9.98], [9.95, 9.95, 9.95], [9.95, 9.96, 9.95]);
        assert_eq!(mfi(&h, &l, &c, &[100.0; 3], 2).unwrap()[2], Some(100.0));
    }
}

use finance_query_types::Candle;

use crate::BacktestResult;

const DAY: i64 = 86_400;

/// Daily bars from a Monday, so weekly buckets line up.
pub(super) fn daily_candles(n: usize) -> Vec<Candle> {
    (0..n)
        .map(|i| {
            let t = i as f64;
            let p = 100.0 + (t * 0.17).sin() * 9.0 + (t * 0.05).cos() * 6.0 + t * 0.06;
            Candle::__new(
                4 * DAY + i as i64 * DAY,
                p,
                p * 1.01,
                p * 0.99,
                p,
                1000.0 + (t * 0.3).sin() * 200.0,
                Some(p),
                None,
            )
        })
        .collect()
}

pub(super) fn assert_same_trades(a: &BacktestResult, b: &BacktestResult) {
    assert!(a.trades.len() > 2, "fixture must trade: {}", a.trades.len());
    assert_eq!(a.trades.len(), b.trades.len());
    for (x, y) in a.trades.iter().zip(&b.trades) {
        assert_eq!(x.entry_timestamp, y.entry_timestamp);
        assert_eq!(x.exit_timestamp, y.exit_timestamp);
        assert_eq!(x.entry_price, y.entry_price);
        assert_eq!(x.exit_price, y.exit_price);
    }
}

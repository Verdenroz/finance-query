//! Cutting one and five day charts to New York sessions.

use chrono::{DateTime, NaiveDate};

use crate::models::calendar::release::new_york_date;
use crate::models::chart::Candle;

/// Calendar days that hold five New York sessions across weekends and holidays.
pub const SESSION_LOOKBACK_DAYS: i64 = 10;

/// Keep the bars of the last `sessions` New York dates in ascending `candles`.
pub fn last_sessions(mut candles: Vec<Candle>, sessions: usize) -> Vec<Candle> {
    let session_of = |c: &Candle| DateTime::from_timestamp(c.timestamp, 0).map(new_york_date);
    let mut dates: Vec<NaiveDate> = candles.iter().filter_map(session_of).collect();
    dates.dedup();
    if let Some(&first) = dates.get(dates.len().saturating_sub(sessions)) {
        candles.retain(|c| session_of(c).is_some_and(|date| date >= first));
    }
    candles
}

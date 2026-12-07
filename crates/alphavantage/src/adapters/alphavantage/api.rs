//! Provider-specific Alpha Vantage operations, re-exported as
//! `finance_query::alphavantage::<name>`.

use crate::adapters::alphavantage::fundamentals;
use finance_query_base::error::Result;
use finance_query_base::models::calendar::{EarningsCalendarEntry, IpoCalendarEntry};

/// Fetch the upcoming earnings calendar (market-wide, not symbol-filtered).
pub async fn earnings_calendar() -> Result<Vec<EarningsCalendarEntry>> {
    let entries = fundamentals::earnings_calendar().await?;
    Ok(entries.into_iter().map(Into::into).collect())
}

/// Fetch the upcoming IPO calendar (market-wide, not symbol-filtered).
pub async fn ipo_calendar() -> Result<Vec<IpoCalendarEntry>> {
    let entries = fundamentals::ipo_calendar().await?;
    Ok(entries.into_iter().map(Into::into).collect())
}

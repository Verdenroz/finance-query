//! Provider-specific Alpha Vantage operations, called as `finance::<name>`.

use crate::error::Result;
use crate::models::calendar::{EarningsCalendarEntry, IpoCalendarEntry};
use crate::providers::alphavantage::AlphaVantageProvider;
use crate::providers::{
    Capability, Fetch, Operation, Provider, ProviderAdapter, ProviderSet, Routes,
};
use std::sync::Arc;

/// Runs `f` against a set holding only Alpha Vantage, routed for `cap`.
async fn via<T, F, Fut>(cap: Capability, f: F) -> Result<T>
where
    F: Fn(Arc<dyn ProviderAdapter>) -> Fut,
    Fut: std::future::Future<Output = Result<T>>,
{
    let set = ProviderSet::new(
        vec![Arc::new(AlphaVantageProvider)],
        Routes::new(Fetch::Sequential).route(cap, [Provider::AlphaVantage]),
    );
    set.fetch(cap, |p| f(Arc::clone(p))).await
}

/// Fetch the upcoming earnings calendar (market-wide, not symbol-filtered).
pub async fn earnings_calendar() -> Result<Vec<EarningsCalendarEntry>> {
    via(Capability::CALENDAR, |p| async move {
        p.as_calendar()
            .ok_or_else(|| p.not_supported(Operation::EarningsCalendar))?
            .fetch_earnings_calendar()
            .await
    })
    .await
}

/// Fetch the upcoming IPO calendar (market-wide, not symbol-filtered).
pub async fn ipo_calendar() -> Result<Vec<IpoCalendarEntry>> {
    via(Capability::CALENDAR, |p| async move {
        p.as_calendar()
            .ok_or_else(|| p.not_supported(Operation::IpoCalendar))?
            .fetch_ipo_calendar()
            .await
    })
    .await
}

//! Nasdaq provider (keyless) — earnings, IPO, dividend, split calendars.

use finance_query_base::error::{FinanceError, Result};
use finance_query_base::providers::Operation;
use finance_query_base::providers::{CalendarProvider, ProviderAdapter, ProviderCore};

#[doc(hidden)]
pub struct NasdaqProvider;

impl ProviderCore for NasdaqProvider {
    fn id(&self) -> finance_query_base::providers::Provider {
        finance_query_base::providers::Provider::Nasdaq
    }
}

#[async_trait::async_trait]
impl CalendarProvider for NasdaqProvider {
    async fn fetch_market_calendar(
        &self,
        kind: finance_query_base::models::calendar::market::CalendarKind,
        range: Option<(chrono::NaiveDate, chrono::NaiveDate)>,
    ) -> Result<Vec<finance_query_base::models::calendar::market::MarketCalendarEntry>> {
        use finance_query_base::models::calendar::market::CalendarKind;

        if !matches!(
            kind,
            CalendarKind::Earnings
                | CalendarKind::Ipo
                | CalendarKind::Dividend
                | CalendarKind::Split
        ) {
            return Err(self.not_supported(Operation::from_calendar(kind)));
        }
        let (from, to) = range.ok_or_else(|| {
            FinanceError::invalid_parameter("range", "this calendar needs a date range")
        })?;
        crate::adapters::nasdaq::fetch_market_calendar_response(kind, from, to).await
    }
}

#[async_trait::async_trait]
impl ProviderAdapter for NasdaqProvider {
    fn accepts_endpoint(&self) -> bool {
        true
    }

    fn as_calendar(&self) -> Option<&dyn CalendarProvider> {
        Some(self)
    }
}

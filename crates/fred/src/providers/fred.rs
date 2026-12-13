//! FRED (Federal Reserve Economic Data) provider implementation.

use finance_query_base::error::Result;
use finance_query_base::providers::Operation;
use finance_query_base::providers::{
    CalendarProvider, EconomicProvider, ProviderAdapter, ProviderCore,
};

#[doc(hidden)]
pub struct FredProvider;

impl ProviderCore for FredProvider {
    fn id(&self) -> finance_query_base::providers::Provider {
        finance_query_base::providers::Provider::Fred
    }
}

#[async_trait::async_trait]
impl EconomicProvider for FredProvider {
    async fn fetch_economic_series(
        &self,
        series_id: &str,
    ) -> Result<finance_query_base::models::economic::EconomicSeries> {
        crate::adapters::fred::fetch_economic_series_response(series_id).await
    }

    async fn fetch_economic_series_as_of(
        &self,
        series_id: &str,
        date: chrono::NaiveDate,
    ) -> Result<finance_query_base::models::economic::EconomicSeries> {
        crate::adapters::fred::economic::catalog::series_as_of(series_id, &date.to_string()).await
    }

    async fn fetch_economic_search(
        &self,
        query: &str,
        limit: u32,
    ) -> Result<Vec<finance_query_base::models::economic::EconomicSeriesMatch>> {
        crate::adapters::fred::economic::catalog::search(query, limit).await
    }

    async fn fetch_economic_categories(
        &self,
        parent_id: i64,
    ) -> Result<Vec<finance_query_base::models::economic::EconomicCategory>> {
        crate::adapters::fred::economic::catalog::categories(parent_id).await
    }

    async fn fetch_economic_releases(
        &self,
    ) -> Result<Vec<finance_query_base::models::economic::EconomicRelease>> {
        crate::adapters::fred::economic::catalog::releases().await
    }

    async fn fetch_economic_release_dates(
        &self,
    ) -> Result<Vec<finance_query_base::models::economic::ReleaseDate>> {
        crate::adapters::fred::release_dates().await
    }

    async fn fetch_economic_latest_observation(
        &self,
        series_id: &str,
    ) -> Result<Option<finance_query_base::models::economic::MacroObservation>> {
        crate::adapters::fred::latest_observation(series_id).await
    }
}

/// FRED's release calendar covers `CalendarKind::Economic` only — it has no
/// earnings, IPO, dividend, split, or holiday data.
#[async_trait::async_trait]
impl CalendarProvider for FredProvider {
    async fn fetch_market_calendar(
        &self,
        kind: finance_query_base::models::calendar::market::CalendarKind,
        range: Option<(chrono::NaiveDate, chrono::NaiveDate)>,
    ) -> Result<Vec<finance_query_base::models::calendar::market::MarketCalendarEntry>> {
        if kind != finance_query_base::models::calendar::market::CalendarKind::Economic {
            return Err(self.not_supported(Operation::from_calendar(kind)));
        }
        let (from, to) = range.ok_or_else(|| {
            finance_query_base::error::FinanceError::invalid_parameter(
                "range",
                "this calendar needs a date range",
            )
        })?;
        crate::adapters::fred::fetch_market_calendar_response(from, to).await
    }
}

#[async_trait::async_trait]
impl ProviderAdapter for FredProvider {
    fn accepts_endpoint(&self) -> bool {
        true
    }

    async fn initialize(&self) -> finance_query_base::error::Result<()> {
        let _ = crate::adapters::fred::build_client()?;
        Ok(())
    }

    fn rate_limit_remaining(&self) -> Option<f64> {
        crate::adapters::fred::rate_limiter().and_then(|l| l.available_estimate())
    }

    fn as_economic(&self) -> Option<&dyn EconomicProvider> {
        Some(self)
    }

    fn as_calendar(&self) -> Option<&dyn CalendarProvider> {
        Some(self)
    }
}

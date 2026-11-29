//! FRED (Federal Reserve Economic Data) provider implementation.

use super::{CalendarProvider, EconomicProvider, ProviderAdapter, ProviderCore};
use crate::error::Result;
use crate::providers::Operation;

#[doc(hidden)]
pub struct FredProvider;

impl ProviderCore for FredProvider {
    fn id(&self) -> super::Provider {
        super::Provider::Fred
    }
}

#[async_trait::async_trait]
impl EconomicProvider for FredProvider {
    async fn fetch_economic_series(
        &self,
        series_id: &str,
    ) -> Result<crate::models::economic::EconomicSeries> {
        crate::adapters::fred::fetch_economic_series_response(series_id).await
    }

    async fn fetch_economic_series_as_of(
        &self,
        series_id: &str,
        date: &str,
    ) -> Result<crate::models::economic::EconomicSeries> {
        crate::adapters::fred::economic::catalog::series_as_of(series_id, date).await
    }

    async fn fetch_economic_search(
        &self,
        query: &str,
        limit: u32,
    ) -> Result<Vec<crate::models::economic::EconomicSeriesMatch>> {
        crate::adapters::fred::economic::catalog::search(query, limit).await
    }

    async fn fetch_economic_categories(
        &self,
        parent_id: i64,
    ) -> Result<Vec<crate::models::economic::EconomicCategory>> {
        crate::adapters::fred::economic::catalog::categories(parent_id).await
    }

    async fn fetch_economic_releases(
        &self,
    ) -> Result<Vec<crate::models::economic::EconomicRelease>> {
        crate::adapters::fred::economic::catalog::releases().await
    }

    async fn fetch_economic_release_dates(
        &self,
    ) -> Result<Vec<crate::models::economic::ReleaseDate>> {
        crate::adapters::fred::release_dates().await
    }

    async fn fetch_economic_latest_observation(
        &self,
        series_id: &str,
    ) -> Result<Option<crate::models::economic::MacroObservation>> {
        crate::adapters::fred::latest_observation(series_id).await
    }
}

/// FRED's release calendar covers `CalendarKind::Economic` only — it has no
/// earnings, IPO, dividend, split, or holiday data.
#[async_trait::async_trait]
impl CalendarProvider for FredProvider {
    async fn fetch_market_calendar(
        &self,
        kind: crate::models::calendar::market::CalendarKind,
        from: &str,
        to: &str,
    ) -> Result<Vec<crate::models::calendar::market::MarketCalendarEntry>> {
        if kind != crate::models::calendar::market::CalendarKind::Economic {
            return Err(self.not_supported(Operation::from_calendar(kind)));
        }
        crate::adapters::fred::fetch_market_calendar_response(from, to).await
    }
}

#[async_trait::async_trait]
impl ProviderAdapter for FredProvider {
    fn accepts_endpoint(&self) -> bool {
        true
    }

    async fn initialize(&self) -> crate::error::Result<()> {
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

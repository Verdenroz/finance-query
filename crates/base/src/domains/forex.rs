//! Forex currency-pair query handle.
//!
//! Created via `Providers::forex`.

use crate::constants::{Interval, TimeRange};
use crate::error::Result;
use crate::models::chart::Chart;

domain_handle! {
    /// A foreign-exchange currency pair backed by configured data providers.
    pub struct ForexPair {
        /// The base (from) currency code (e.g., `"USD"`).
        from, from,
        /// The quote (to) currency code (e.g., `"EUR"`).
        to, to,
    }
    cache: crate::models::forex::ForexQuote, chart
}

impl ForexPair {
    /// Fetch the current exchange rate for this currency pair.
    ///
    /// A blank side fails with
    /// [`FinanceError::InvalidParameter`](crate::error::FinanceError::InvalidParameter)
    /// before any request, here and in [`chart`](Self::chart).
    pub async fn quote(&self) -> Result<crate::models::forex::ForexQuote> {
        let (from, to) = self.sides()?;
        fetch_via_two!(
            self,
            from,
            to,
            FOREX,
            as_forex,
            ForexQuote,
            fetch_forex_quote
        )
    }

    /// Fetch historical OHLCV candles for this currency pair.
    ///
    /// The pair is mapped to the `CHART` route's symbol form `"{FROM}{TO}=X"`
    /// (e.g. `"USDEUR=X"`, the Yahoo FX convention).
    pub async fn chart(&self, interval: Interval, range: TimeRange) -> Result<Chart> {
        let (from, to) = self.sides()?;
        fetch_chart_via!(
            self,
            chart_symbol(&from, &to),
            interval,
            range,
            crate::models::quote::QuoteType::Currency
        )
    }

    /// Fetch historical candles over `range` at a sensible default interval
    /// ([`TimeRange::default_interval`]).
    pub async fn history(&self, range: TimeRange) -> Result<Chart> {
        self.chart(range.default_interval(), range).await
    }

    fn sides(&self) -> Result<(std::sync::Arc<str>, std::sync::Arc<str>)> {
        Ok((side("from", &self.from)?, side("to", &self.to)?))
    }
}

impl_chartable_analytics!(ForexPair, crate::risk::TradingCalendar::Forex);

/// `code` trimmed, or an `InvalidParameter` on `param` when it is blank.
fn side(param: &str, code: &std::sync::Arc<str>) -> Result<std::sync::Arc<str>> {
    match code.trim() {
        "" => Err(crate::error::FinanceError::invalid_parameter(
            param,
            "must not be blank",
        )),
        trimmed => Ok(crate::kit::common::reuse_trimmed(code, trimmed)),
    }
}

/// Map a currency pair to the `CHART` route's symbol form `"{FROM}{TO}=X"`
/// (the Yahoo FX convention, e.g. `"USDEUR=X"`).
fn chart_symbol(from: &str, to: &str) -> String {
    format!("{from}{to}=X")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_chart_annualises_on_the_currency_calendar_whoever_serves_it() {
        use crate::providers::mock::{CountingProvider, provider_set};

        let pair = ForexPair::with_providers(
            "EUR".into(),
            "USD".into(),
            provider_set(CountingProvider::new()),
        );
        let chart = pair
            .chart(Interval::OneDay, TimeRange::OneMonth)
            .await
            .unwrap();

        assert_eq!(chart.meta.bars_per_year(Interval::OneDay), 260.0);
    }

    #[test]
    fn chart_symbol_uses_yahoo_fx_convention() {
        assert_eq!(chart_symbol("USD", "EUR"), "USDEUR=X");
        assert_eq!(chart_symbol("GBP", "JPY"), "GBPJPY=X");
    }

    #[tokio::test]
    async fn a_blank_side_is_refused_before_any_request() {
        use crate::error::FinanceError;
        use crate::providers::mock::{CountingProvider, provider_set};

        for (from, to, side) in [("", "", "from"), ("USD", " ", "to"), ("  ", "EUR", "from")] {
            let provider = CountingProvider::new();
            let pair = ForexPair::with_providers(
                from.into(),
                to.into(),
                provider_set(std::sync::Arc::clone(&provider)),
            );
            for result in [
                pair.quote().await.map(|_| ()),
                pair.chart(Interval::OneDay, TimeRange::OneMonth)
                    .await
                    .map(|_| ()),
            ] {
                assert!(
                    matches!(&result, Err(FinanceError::InvalidParameter { param, .. }) if param == side),
                    "{from:?}/{to:?}: {result:?}"
                );
            }
            assert_eq!(provider.charts(), 0, "{from:?}/{to:?}");
        }
    }
}

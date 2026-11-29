//! Every provider bridge the facade can build.

use std::sync::Arc;

use super::build::{Factory, plain, yahoo_factory};
use super::*;

/// A provider appears at most once; `registry_has_no_duplicate_ids` enforces it.
pub(crate) const REGISTRY: &[(Provider, Factory)] = &[
    (Provider::Yahoo, yahoo_factory),
    #[cfg(feature = "polygon")]
    plain!(Provider::Polygon, polygon::PolygonProvider),
    #[cfg(feature = "fmp")]
    plain!(Provider::Fmp, fmp::FmpProvider),
    #[cfg(feature = "alphavantage")]
    plain!(Provider::AlphaVantage, alphavantage::AlphaVantageProvider),
    #[cfg(feature = "crypto")]
    plain!(Provider::CoinGecko, coingecko::CoinGeckoProvider),
    #[cfg(feature = "fred")]
    plain!(Provider::Fred, fred::FredProvider),
    #[cfg(feature = "worldbank")]
    plain!(Provider::WorldBank, worldbank::WorldBankProvider),
    #[cfg(feature = "fiscaldata")]
    plain!(Provider::FiscalData, fiscaldata::FiscalDataProvider),
    #[cfg(feature = "bls")]
    plain!(Provider::Bls, bls::BlsProvider),
    #[cfg(feature = "frankfurter")]
    plain!(Provider::Frankfurter, frankfurter::FrankfurterProvider),
    #[cfg(feature = "binance")]
    plain!(Provider::Binance, binance::BinanceProvider),
    #[cfg(feature = "kraken")]
    plain!(Provider::Kraken, kraken::KrakenProvider),
    #[cfg(feature = "finra")]
    plain!(Provider::Finra, finra::FinraProvider),
    #[cfg(feature = "defi")]
    plain!(Provider::DefiLlama, defillama::DefiLlamaProvider),
    #[cfg(feature = "gdelt")]
    plain!(Provider::Gdelt, gdelt::GdeltProvider),
    #[cfg(feature = "cftc")]
    plain!(Provider::Cftc, cftc::CftcProvider),
    #[cfg(feature = "nasdaq")]
    plain!(Provider::Nasdaq, nasdaq::NasdaqProvider),
    #[cfg(feature = "wikipedia")]
    plain!(Provider::Wikipedia, wikipedia::WikipediaProvider),
    #[cfg(any(feature = "housetrades", feature = "senatetrades"))]
    plain!(
        Provider::CongressTrades,
        congresstrades::CongressTradesProvider
    ),
    plain!(Provider::Edgar, edgar::EdgarProvider),
    plain!(
        Provider::LocalMarketCalendar,
        market_calendar::LocalMarketCalendarProvider
    ),
    plain!(
        Provider::LocalExchange,
        local_exchanges::LocalExchangeProvider
    ),
];

#[cfg(test)]
mod tests {
    use super::super::build::factory_for;
    use super::*;
    use crate::adapters::yahoo::client::ClientConfig;

    #[test]
    fn every_built_in_provider_has_an_adapter() {
        let config = ClientConfig::default();
        for provider in Provider::all() {
            let mut session = None;
            assert!(
                factory_for(REGISTRY, provider)
                    .is_ok_and(|build| build(&config, &mut session).is_ok()),
                "{provider} is not in REGISTRY"
            );
        }
    }

    #[test]
    fn registry_has_no_duplicate_ids() {
        for (i, (id, _)) in REGISTRY.iter().enumerate() {
            assert!(
                REGISTRY[..i].iter().all(|(earlier, _)| earlier != id),
                "{id} is registered twice"
            );
        }
    }
}

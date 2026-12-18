//! Every provider bridge the facade can build.

use super::build::{Factory, plain};
use super::yahoo_factory;
use super::*;

/// A provider appears at most once; `registry_has_no_duplicate_ids` enforces it.
pub(crate) const REGISTRY: &[(Provider, Factory)] = &[
    (Provider::Yahoo, yahoo_factory),
    #[cfg(feature = "massive")]
    plain!(
        Provider::Massive,
        finance_query_massive::providers::massive::MassiveProvider
    ),
    #[cfg(feature = "fmp")]
    plain!(
        Provider::Fmp,
        finance_query_fmp::providers::fmp::FmpProvider
    ),
    #[cfg(feature = "alphavantage")]
    plain!(
        Provider::AlphaVantage,
        finance_query_alphavantage::providers::alphavantage::AlphaVantageProvider
    ),
    #[cfg(feature = "coingecko")]
    plain!(
        Provider::CoinGecko,
        finance_query_coingecko::providers::coingecko::CoinGeckoProvider
    ),
    #[cfg(feature = "fred")]
    plain!(
        Provider::Fred,
        finance_query_fred::providers::fred::FredProvider
    ),
    #[cfg(feature = "worldbank")]
    plain!(
        Provider::WorldBank,
        finance_query_worldbank::providers::worldbank::WorldBankProvider
    ),
    #[cfg(feature = "fiscaldata")]
    plain!(
        Provider::FiscalData,
        finance_query_fiscaldata::providers::fiscaldata::FiscalDataProvider
    ),
    #[cfg(feature = "bls")]
    plain!(
        Provider::Bls,
        finance_query_bls::providers::bls::BlsProvider
    ),
    #[cfg(feature = "frankfurter")]
    plain!(
        Provider::Frankfurter,
        finance_query_frankfurter::providers::frankfurter::FrankfurterProvider
    ),
    #[cfg(feature = "binance")]
    plain!(
        Provider::Binance,
        finance_query_binance::providers::binance::BinanceProvider
    ),
    #[cfg(feature = "kraken")]
    plain!(
        Provider::Kraken,
        finance_query_kraken::providers::kraken::KrakenProvider
    ),
    #[cfg(feature = "finra")]
    plain!(
        Provider::Finra,
        finance_query_finra::providers::finra::FinraProvider
    ),
    #[cfg(feature = "defillama")]
    plain!(
        Provider::DefiLlama,
        finance_query_defillama::providers::defillama::DefiLlamaProvider
    ),
    #[cfg(feature = "gdelt")]
    plain!(
        Provider::Gdelt,
        finance_query_gdelt::providers::gdelt::GdeltProvider
    ),
    #[cfg(feature = "cftc")]
    plain!(
        Provider::Cftc,
        finance_query_cftc::providers::cftc::CftcProvider
    ),
    #[cfg(feature = "nasdaq")]
    plain!(
        Provider::Nasdaq,
        finance_query_nasdaq::providers::nasdaq::NasdaqProvider
    ),
    #[cfg(feature = "wikipedia")]
    plain!(
        Provider::Wikipedia,
        finance_query_wikipedia::providers::wikipedia::WikipediaProvider
    ),
    #[cfg(any(feature = "housetrades", feature = "senatetrades"))]
    plain!(
        Provider::CongressTrades,
        finance_query_congress::providers::congresstrades::CongressTradesProvider
    ),
    plain!(
        Provider::Edgar,
        finance_query_edgar::providers::edgar::EdgarProvider
    ),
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
    use finance_query_base::support::config::ClientConfig;

    #[test]
    fn every_built_in_provider_has_an_adapter() {
        let config = ClientConfig::default();
        for provider in Provider::all() {
            let mut extensions = Extensions::new();
            assert!(
                factory_for(REGISTRY, provider)
                    .is_ok_and(|build| build(&config, &mut extensions).is_ok()),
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

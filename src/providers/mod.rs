//! Multi-provider financial data aggregation.

pub use finance_query_core::providers::*;

#[cfg(feature = "alphavantage")]
pub(crate) use finance_query_alphavantage::providers::alphavantage;
#[cfg(feature = "binance")]
pub(crate) use finance_query_binance::providers::binance;
#[cfg(feature = "bls")]
pub(crate) use finance_query_bls::providers::bls;
#[cfg(feature = "cftc")]
pub(crate) use finance_query_cftc::providers::cftc;
#[cfg(feature = "crypto")]
pub(crate) use finance_query_coingecko::providers::coingecko;
pub mod config;
#[cfg(any(feature = "housetrades", feature = "senatetrades"))]
pub(crate) use finance_query_congress::providers::congresstrades;
#[cfg(feature = "defi")]
pub(crate) use finance_query_defillama::providers::defillama;
#[cfg(feature = "finra")]
pub(crate) use finance_query_finra::providers::finra;
#[cfg(feature = "fiscaldata")]
pub(crate) use finance_query_fiscaldata::providers::fiscaldata;
#[cfg(feature = "fmp")]
pub(crate) use finance_query_fmp::providers::fmp;
#[cfg(feature = "frankfurter")]
pub(crate) use finance_query_frankfurter::providers::frankfurter;
#[cfg(feature = "gdelt")]
pub(crate) use finance_query_gdelt::providers::gdelt;
#[cfg(feature = "kraken")]
pub(crate) use finance_query_kraken::providers::kraken;
#[cfg(feature = "nasdaq")]
pub(crate) use finance_query_nasdaq::providers::nasdaq;
#[cfg(feature = "polygon")]
pub(crate) use finance_query_polygon::providers::polygon;
mod registry;
#[cfg(feature = "wikipedia")]
pub(crate) use finance_query_wikipedia::providers::wikipedia;
#[cfg(feature = "worldbank")]
pub(crate) use finance_query_worldbank::providers::worldbank;

pub(crate) use registry::REGISTRY;

#[cfg(test)]
mod registry_tests;
#[cfg(all(test, any(feature = "fmp", feature = "polygon")))]
mod statement_metrics_tests;

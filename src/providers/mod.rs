//! Multi-provider financial data aggregation.

pub use finance_query_base::providers::*;

pub mod config;
mod defaults;
mod recommendation;
mod registry;

#[cfg(feature = "fred")]
pub(crate) use defaults::solo_set;
pub(crate) use defaults::{shared_yahoo_set, yahoo_factory};
pub(crate) use recommendation::recommendation_from_similar;
pub(crate) use registry::REGISTRY;

#[cfg(test)]
mod registry_tests;
#[cfg(all(test, any(feature = "fmp", feature = "massive")))]
mod statement_metrics_tests;

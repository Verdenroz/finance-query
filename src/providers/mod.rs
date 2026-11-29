//! Multi-provider financial data aggregation.

pub use finance_query_core::providers::*;

pub mod config;
mod registry;

pub(crate) use registry::REGISTRY;

#[cfg(test)]
mod registry_tests;
#[cfg(all(test, any(feature = "fmp", feature = "polygon")))]
mod statement_metrics_tests;

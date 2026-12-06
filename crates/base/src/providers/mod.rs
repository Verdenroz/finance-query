//! Multi-provider financial data aggregation.

pub(crate) mod adapter;
pub(crate) mod health;
pub(crate) mod retry;

#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub mod mock;

pub mod edgar;
#[cfg(feature = "fred")]
pub mod fred;
pub mod local_exchanges;
pub mod market_calendar;
pub(crate) mod types;
pub mod yahoo;
mod yahoo_ttm;

pub use adapter::CryptoProvider;
pub use adapter::EconomicProvider;
pub use adapter::ForexProvider;
/// Not part of the stable public API — see [`ProviderAdapter`].
#[doc(hidden)]
pub use adapter::{
    CalendarProvider, ChartProvider, CommoditiesProvider, CorporateProvider, DiscoveryProvider,
    FilingsProvider, FundamentalsProvider, FuturesProvider, IndicesProvider, MarketProvider,
    OptionsProvider, ProviderAdapter, ProviderCore, QuoteProvider,
};
pub use health::ProviderHealth;
pub use retry::RetryPolicy;

pub mod build;
mod convert;
mod extensions;
mod operation;
mod page;
pub mod routes;
mod set;
pub mod statement_metrics;
mod stock_bars;
pub mod stock_listing;

#[cfg(feature = "fred")]
pub use build::solo_set;
pub use build::{BUILTIN, build_providers, shared_yahoo_set};
pub use convert::{build_financial_statement, build_options, range_to_dates};
#[allow(unused_imports)] // each is used only by a feature-gated provider bridge
pub use extensions::Extensions;
pub use finance_query_types::Capability;
pub use finance_query_types::{CustomId, Provider};
pub use operation::Operation;
pub use page::{PageCursor, ProviderPage};
pub use routes::{Fetch, Routes};
pub use set::ProviderSet;
pub use stock_bars::StockBarsRequest;
pub use stock_listing::StockListingRequest;

#[cfg(test)]
mod custom_adapter_tests;
#[cfg(test)]
mod tests;

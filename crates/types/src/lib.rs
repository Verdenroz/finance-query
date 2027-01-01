//! Shared data types and constants for finance-query.
//!
//! This crate backs the `finance-query` facade, which re-exports every public
//! item at its documented path. Depend on `finance-query` instead.

mod capability;
mod chart;
/// Enums and string constants shared across providers.
pub mod constants;
#[cfg(feature = "dataframe")]
mod dataframe;
mod frame_enum;
#[cfg(feature = "indicators")]
pub mod indicators;
mod parse_error;
#[doc(hidden)]
pub mod perf_metrics;
mod provider;
mod ticker_key;

pub use capability::Capability;
pub use chart::{Candle, Dividend};
pub use frame_enum::FrameEnum;
pub use parse_error::ParseEnumError;
pub use provider::{CustomId, Provider};
pub use ticker_key::{preferred_share, ticker_key};

#[cfg(feature = "dataframe")]
pub use dataframe::ToDataFrame;
#[cfg(feature = "dataframe")]
#[doc(hidden)]
pub use dataframe::derive as __dataframe;
#[cfg(feature = "dataframe")]
pub use finance_query_derive::ToDataFrame;
#[cfg(feature = "dataframe")]
#[doc(hidden)]
pub use polars;

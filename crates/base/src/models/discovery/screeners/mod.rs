//! Screener models.
//!
//! Predefined screener results (most actives, day gainers, day losers, most shorted, growth
//! stocks, undervalued stocks, and more) and the typed custom screener: numeric and
//! categorical fields, boolean filters, queries and result pages.

mod categories;
mod fields;
mod filter;
mod info;
mod options;
mod query;
mod quote;
mod response;
mod results;
mod values;

mod sealed {
    /// Keeps the screener traits implementable only in this crate.
    pub trait Sealed {}
}

#[cfg(test)]
mod tests;

pub use categories::{
    EquityCategoryCondition, EquityExchange, EquityIndustry, EquityPeerGroup, EquityRegion,
    EquitySector, FundCategory, FundCategoryCondition, FundExchange, ScreenerCategory,
    ScreenerCategoryField, ScreenerValue,
};
pub use fields::{EquityField, FundField, ScreenerField, ScreenerUnit};
pub use filter::{EquityFilter, FundFilter, ScreenerComparison, ScreenerFilter, ScreenerOperator};
pub use info::{ScreenerFieldInfo, ScreenerFieldKind};
pub use options::ScreenerOptions;
pub use query::{
    EquityScreenerQuery, FundScreenerQuery, ScreenerQuery, ScreenerQuoteType, SortOrder,
};
pub use quote::ScreenerQuote;
pub use response::ScreenerResults;
pub use results::{CustomScreenerResults, ScreenerRow};
pub use values::{ScreenerFundCategory, ScreenerPeerGroup};

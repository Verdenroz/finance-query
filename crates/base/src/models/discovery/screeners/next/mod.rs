//! Typed custom screener: numeric and categorical fields, boolean filters and queries.

mod categories;
mod fields;
mod filter;
mod info;
mod query;
mod results;

pub use categories::{
    EquityCategoryCondition, EquityExchange, EquityIndustry, EquityPeerGroup, EquityRegion,
    EquitySector, FundCategory, FundCategoryCondition, FundExchange, ScreenerCategory,
    ScreenerValue,
};
pub use fields::{EquityField, FundField, ScreenerField, ScreenerUnit};
pub use filter::{EquityFilter, FundFilter, ScreenerComparison, ScreenerFilter};
pub use info::{ScreenerFieldInfo, ScreenerFieldKind};
pub use query::{
    EquityScreenerQuery, FundScreenerQuery, ScreenerQuery, ScreenerQuoteType, SortOrder,
};
pub use results::{CustomScreenerResults, ScreenerRow};

#[cfg(test)]
mod tests;

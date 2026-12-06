//! Data models for macro-economic sources (FRED, US Treasury).
//!
//! Re-exports canonical types from `finance_query_base::models::economic`.

pub use finance_query_base::models::economic::{
    MacroObservation, MacroSeries, ReleaseDate, TreasuryYield,
};

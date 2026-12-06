//! The Yahoo Finance adapter for finance-query. Internal: depend on `finance-query` instead.

pub(crate) use finance_query_base::models;
pub(crate) use finance_query_base::*;
pub(crate) use finance_query_types::constants;

macro_rules! log_target {
    () => {
        ::const_format::str_replace!(module_path!(), "finance_query_yahoo", "finance_query")
    };
}

#[cfg(feature = "bench-internals")]
pub mod bench;
#[cfg(feature = "fuzzing")]
pub mod fuzz;

pub mod adapters {
    pub mod yahoo;
    pub(crate) use finance_query_base::support::common;
    pub(crate) use finance_query_edgar::adapters::edgar;
}

pub mod providers {
    pub mod yahoo;
    mod yahoo_ttm;
    pub(crate) use finance_query_base::providers::*;
}

pub mod scrapers {
    pub mod stockanalysis;
    pub(crate) mod yahoo_earnings;
    pub mod yahoo_exchanges;
    pub(crate) use finance_query_base::support::scrapers::html;
}

pub mod streaming {
    pub mod yahoo;
    pub(crate) use finance_query_base::support::streaming::*;
}

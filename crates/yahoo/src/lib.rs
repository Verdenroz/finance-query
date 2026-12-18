//! The Yahoo Finance adapter for finance-query. Internal: depend on `finance-query` instead.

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
}

pub mod providers {
    pub mod yahoo;
    mod yahoo_ttm;
}

pub mod scrapers {
    pub mod stockanalysis;
    pub(crate) mod yahoo_earnings;
    pub mod yahoo_exchanges;
}

pub mod streaming {
    pub mod yahoo;
}

//! The CFTC adapter for finance-query. Internal: depend on `finance-query` instead.

macro_rules! log_target {
    () => {
        ::const_format::str_replace!(module_path!(), "finance_query_cftc", "finance_query")
    };
}

pub mod adapters {
    pub mod cftc;
}

pub mod providers {
    pub mod cftc;
}

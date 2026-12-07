//! The Nasdaq adapter for finance-query. Internal: depend on `finance-query` instead.

macro_rules! log_target {
    () => {
        ::const_format::str_replace!(module_path!(), "finance_query_nasdaq", "finance_query")
    };
}

pub mod adapters {
    pub mod nasdaq;
}

pub mod providers {
    pub mod nasdaq;
}

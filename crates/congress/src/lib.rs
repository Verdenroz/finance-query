//! The Congress adapter for finance-query. Internal: depend on `finance-query` instead.

macro_rules! log_target {
    () => {
        ::const_format::str_replace!(module_path!(), "finance_query_congress", "finance_query")
    };
}

pub mod adapters {
    #[cfg(feature = "house")]
    pub mod housetrades;
    #[cfg(feature = "senate")]
    pub mod senatetrades;
}

pub mod providers {
    #[cfg(any(feature = "house", feature = "senate"))]
    pub mod congresstrades;
}

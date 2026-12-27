//! The SEC EDGAR adapter for finance-query. Internal: depend on `finance-query` instead.

macro_rules! log_target {
    () => {
        ::const_format::str_replace!(module_path!(), "finance_query_edgar", "finance_query")
    };
}

pub mod adapters {
    pub mod edgar;
}

pub mod providers {
    pub mod edgar;
}

pub(crate) mod scrapers {}

pub mod streaming {
    pub mod edgar;
}

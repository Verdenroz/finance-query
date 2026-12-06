//! The SEC EDGAR adapter for finance-query. Internal: depend on `finance-query` instead.

pub(crate) use finance_query_base::models;
pub(crate) use finance_query_base::support::{feeds, rate_limiter};
pub(crate) use finance_query_base::*;

macro_rules! log_target {
    () => {
        ::const_format::str_replace!(module_path!(), "finance_query_edgar", "finance_query")
    };
}

pub mod adapters {
    pub mod edgar;
    pub(crate) use finance_query_base::support::keys;
}

pub mod providers {
    pub mod edgar;
    pub(crate) use finance_query_base::providers::*;
}

pub(crate) mod scrapers {
    pub(crate) use finance_query_base::support::scrapers::html;
}

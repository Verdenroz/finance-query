//! The OpenFIGI adapter for finance-query. Internal: depend on `finance-query` instead.

pub(crate) use finance_query_core::*;
pub(crate) use finance_query_core::{models, support::rate_limiter};

macro_rules! log_target {
    () => {
        ::const_format::str_replace!(module_path!(), "finance_query_openfigi", "finance_query")
    };
}

pub mod adapters {
    pub mod openfigi;
    pub(crate) use finance_query_core::support::common;
}

//! The Congress adapter for finance-query. Internal: depend on `finance-query` instead.

pub(crate) use finance_query_core::*;
pub(crate) use finance_query_core::{models, support::rate_limiter};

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
    pub(crate) use finance_query_core::support::{common, keys, singleton};
}

pub mod providers {
    #[cfg(any(feature = "house", feature = "senate"))]
    pub mod congresstrades;
    pub(crate) use finance_query_core::providers::*;
}

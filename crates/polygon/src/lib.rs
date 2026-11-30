//! The Polygon adapter for finance-query. Internal: depend on `finance-query` instead.

pub(crate) use finance_query_base::*;
pub(crate) use finance_query_base::{models, support::rate_limiter};

macro_rules! log_target {
    () => {
        ::const_format::str_replace!(module_path!(), "finance_query_polygon", "finance_query")
    };
}

pub mod adapters {
    pub mod polygon;
    pub(crate) use finance_query_base::support::{common, keys, singleton};
}

pub mod providers {
    pub mod polygon;
    pub(crate) use finance_query_base::providers::*;
}

pub mod streaming {
    pub mod polygon;
    pub(crate) use finance_query_base::support::streaming::*;
}

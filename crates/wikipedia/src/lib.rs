//! The Wikipedia adapter for finance-query. Internal: depend on `finance-query` instead.

pub(crate) use finance_query_core::*;
pub(crate) use finance_query_core::{
    models,
    support::{rate_limiter, scrapers},
};

pub mod adapters {
    pub mod wikipedia;
    pub(crate) use finance_query_core::support::{common, singleton};
}

pub mod providers {
    pub mod wikipedia;
    pub(crate) use finance_query_core::providers::*;
}

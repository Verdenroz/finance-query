//! The Wikipedia adapter for finance-query. Internal: depend on `finance-query` instead.

pub(crate) use finance_query_base::*;
pub(crate) use finance_query_base::{
    models,
    support::{rate_limiter, scrapers},
};

pub mod adapters {
    pub mod wikipedia;
    pub(crate) use finance_query_base::support::{common, singleton};
}

pub mod providers {
    pub mod wikipedia;
    pub(crate) use finance_query_base::providers::*;
}

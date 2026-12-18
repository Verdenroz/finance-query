//! The Frankfurter adapter for finance-query. Internal: depend on `finance-query` instead.

macro_rules! log_target {
    () => {
        ::const_format::str_replace!(module_path!(), "finance_query_frankfurter", "finance_query")
    };
}

pub mod adapters {
    pub mod frankfurter;
}

pub mod providers {
    pub mod frankfurter;
}

//! The Massive adapter for finance-query. Internal: depend on `finance-query` instead.

macro_rules! log_target {
    () => {
        ::const_format::str_replace!(module_path!(), "finance_query_massive", "finance_query")
    };
}

pub mod adapters {
    pub mod massive;
}

pub mod providers {
    pub mod massive;
}

pub mod streaming {
    pub mod massive;
}

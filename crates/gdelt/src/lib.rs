//! The GDELT adapter for finance-query. Internal: depend on `finance-query` instead.

macro_rules! log_target {
    () => {
        ::const_format::str_replace!(module_path!(), "finance_query_gdelt", "finance_query")
    };
}

pub mod adapters {
    pub mod gdelt;
}

pub mod providers {
    pub mod gdelt;
}

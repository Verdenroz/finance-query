//! The Binance adapter for finance-query. Internal: depend on `finance-query` instead.

macro_rules! log_target {
    () => {
        ::const_format::str_replace!(module_path!(), "finance_query_binance", "finance_query")
    };
}

pub mod adapters {
    pub mod binance;
}

pub mod providers {
    pub mod binance;
}

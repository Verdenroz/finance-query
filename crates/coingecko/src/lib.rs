//! The CoinGecko adapter for finance-query. Internal: depend on `finance-query` instead.

macro_rules! log_target {
    () => {
        ::const_format::str_replace!(module_path!(), "finance_query_coingecko", "finance_query")
    };
}

pub mod adapters {
    pub mod coingecko;
}

pub mod providers {
    pub mod coingecko;
}

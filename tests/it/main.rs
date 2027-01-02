mod backtest_annualization;
mod backtesting_margin_leverage;
mod batch_symbol_case;
mod calendar_dispatch;
mod custom_provider;
mod custom_stock_adapter;
#[cfg(feature = "dataframe")]
mod dataframe_lazy;
mod doc_binance;
mod doc_bls;
mod doc_defillama;
mod doc_finra;
mod doc_fiscaldata;
mod doc_frankfurter;
mod doc_kraken;
mod doc_openfigi;
mod doc_worldbank;
mod domain_charts;
mod edgar_endpoint;
mod feed_status;
mod fmp_catalog;
mod fmp_delisted;
mod fmp_fails_to_deliver;
mod fmp_page_progress;
mod fmp_pages;
mod init_macro;
mod keyless_endpoints;
mod log_targets;
mod massive_filings;
mod minute_bar_sources;
mod not_found_symbol;
mod provider_handles;
mod provider_introspection;
mod provider_trait_types;
mod provider_wire_format;
mod quote_round_trip;
mod screener_docs_tables;
mod screener_live;
mod stock_ingestion_api;
mod tickers_symbol_errors;
mod yahoo_endpoint;
mod yahoo_preferred_spelling;

fn day(value: &str) -> finance_query::NaiveDate {
    value.parse().unwrap()
}

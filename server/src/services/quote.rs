use crate::cache::{self, Cache};
use finance_query::ticker_key;
use finance_query::{Ticker, Tickers};
use tracing::info;

use super::{ServiceError, ServiceResult, lang_key};

pub async fn get_quote(
    cache: &Cache,
    symbol: &str,
    logo: bool,
    lang: Option<&str>,
) -> ServiceResult {
    let logo_str = if logo { "1" } else { "0" };
    let cache_key = Cache::key("quote", &[&*ticker_key(symbol), logo_str, lang_key(lang)]);
    let symbol = symbol.to_string();
    let lang = lang.map(str::to_string);

    cache
        .get_or_fetch(
            &cache_key,
            cache::ttl::QUOTES,
            cache::is_market_open(),
            || async move {
                let builder = Ticker::builder(&symbol);
                let builder = if logo { builder.logo() } else { builder };
                let builder = match &lang {
                    Some(lang) => {
                        let builder = builder.lang(lang);
                        #[cfg(feature = "translation")]
                        let builder =
                            builder.translate_to(finance_query::translation::Lang::parse(lang)?);
                        builder
                    }
                    None => builder,
                };
                let ticker = builder.build().await?;
                let quote = ticker.quote::<finance_query::format::Both>().await?;
                info!("Successfully fetched quote for {}", symbol);
                serde_json::to_value(&quote).map_err(|e| Box::new(e) as ServiceError)
            },
        )
        .await
}

pub async fn get_quotes(
    cache: &Cache,
    symbols: Vec<&str>,
    logo: bool,
    lang: Option<&str>,
) -> ServiceResult {
    let mut symbols = symbols;
    symbols.sort();
    let logo_str = if logo { "1" } else { "0" };
    let symbols_key = Cache::symbols_key(&symbols);
    let cache_key = Cache::key("quotes", &[&symbols_key, logo_str, lang_key(lang)]);
    let lang = lang.map(str::to_string);

    cache
        .get_or_fetch(
            &cache_key,
            cache::ttl::QUOTES,
            cache::is_market_open(),
            || async move {
                let builder = Tickers::builder(symbols);
                let builder = if logo { builder.logo() } else { builder };
                let builder = match &lang {
                    Some(lang) => {
                        let builder = builder.lang(lang);
                        #[cfg(feature = "translation")]
                        let builder =
                            builder.translate_to(finance_query::translation::Lang::parse(lang)?);
                        builder
                    }
                    None => builder,
                };
                let tickers = builder.build().await?;
                let batch_response = tickers.quotes().await?;
                info!(
                    "Batch fetch complete: {} success, {} errors",
                    batch_response.success_count(),
                    batch_response.error_count()
                );
                serde_json::to_value(&batch_response).map_err(|e| Box::new(e) as ServiceError)
            },
        )
        .await
}

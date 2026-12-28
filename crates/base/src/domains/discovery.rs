//! Symbol discovery handle.
//!
//! Created via `Providers::discovery`.

use std::sync::Arc;

use chrono::NaiveDate;

use crate::error::Result;
use crate::models::discovery::reference::{
    ExchangeInfo, ScreenCriteria, ScreenResults, SymbolDetails, SymbolMatch,
};
use crate::providers::Capability;

domain_handle! {
    /// Symbol discovery backed by configured data providers.
    ///
    /// Unlike `finance::search` (a Yahoo-only convenience shortcut),
    /// this routes through [`Capability::DISCOVERY`], so it honours the provider
    /// priority configured on `Providers::builder`
    /// and falls back across providers.
    pub struct Discovery
    caches: {
        cache: Vec<SymbolMatch>,
        details_cache: SymbolDetails,
    }
}

impl Discovery {
    /// Fetch one independently addressable delisted page (zero-based).
    ///
    /// `limit` must be in 1 to 100 and `page` below 10,000.
    ///
    /// Callers fetching pages in parallel must check contiguous coverage,
    /// repeated records and the empty terminal page. Unlike
    /// [`delisted_stocks_page`](Self::delisted_stocks_page), this does not carry
    /// scan-progress validation.
    pub async fn delisted_stocks_page_at(&self, limit: u32, page: u32) -> Result<Vec<SymbolMatch>> {
        dispatch_via!(
            self,
            DISCOVERY,
            as_discovery,
            DelistedStocksPageAt,
            fetch_delisted_stocks_page_at,
            [],
            limit,
            page
        )
    }

    /// Fetch one delisted-stock page of 1 to 100 rows. Persist the returned cursor
    /// with the records and pass it back with the same `limit`.
    pub async fn delisted_stocks_page(
        &self,
        limit: u32,
        cursor: Option<&crate::PageCursor>,
    ) -> Result<crate::ProviderPage<SymbolMatch>> {
        self.providers
            .fetch_paged(
                Capability::DISCOVERY,
                crate::Operation::DelistedStocksPage,
                &limit.to_string(),
                cursor,
                |p| {
                    let p = Arc::clone(p);
                    async move {
                        p.as_discovery()
                            .ok_or_else(|| p.not_supported(crate::Operation::DelistedStocksPage))?
                            .fetch_delisted_stocks_page(limit, cursor)
                            .await
                    }
                },
            )
            .await
    }

    /// Fetch the current provider-wide symbol directory. Active status can be unknown.
    pub async fn stock_list(&self) -> Result<Vec<SymbolMatch>> {
        dispatch_via!(
            self,
            DISCOVERY,
            as_discovery,
            StockList,
            fetch_stock_list,
            []
        )
    }

    /// Fetch one numbered bulk-profile part. No additional parts are downloaded or cached.
    /// An empty part is returned as empty; access and transport failures remain errors.
    pub async fn company_profiles_bulk(&self, part: u32) -> Result<Vec<crate::CompanyProfile>> {
        dispatch_via!(
            self,
            DISCOVERY,
            as_discovery,
            CompanyProfilesBulk,
            fetch_company_profiles_bulk,
            [],
            part
        )
    }

    /// Download one dated stock-directory page. Continuations never change providers.
    pub async fn stock_listings_page(
        &self,
        request: &crate::StockListingRequest,
        cursor: Option<&crate::PageCursor>,
    ) -> Result<crate::ProviderPage<crate::StockListing>> {
        self.providers
            .fetch_paged(
                Capability::DISCOVERY,
                crate::Operation::StockListingsPage,
                &request.cursor_identity(),
                cursor,
                |p| {
                    let p = Arc::clone(p);
                    async move {
                        p.as_discovery()
                            .ok_or_else(|| p.not_supported(crate::Operation::StockListingsPage))?
                            .fetch_stock_listings_page(request, cursor)
                            .await
                    }
                },
            )
            .await
    }

    /// Fetch details as of `date`, independently of undated detail cache entries.
    pub async fn details_at(&self, symbol: &str, date: NaiveDate) -> Result<SymbolDetails> {
        let symbol = crate::kit::common::validate_symbol(symbol)?;
        let key = serde_json::to_string(&("details_at", symbol, date))?;
        self.details_cache
            .get_or_try(key, || async {
                self.providers
                    .fetch(Capability::DISCOVERY, |p| {
                        let p = Arc::clone(p);
                        async move {
                            p.as_discovery()
                                .ok_or_else(|| p.not_supported(crate::Operation::SymbolDetailsAt))?
                                .fetch_symbol_details_at(symbol, date)
                                .await
                        }
                    })
                    .await
            })
            .await
    }

    /// Every ticker a security has traded under, oldest first. `id` is a ticker
    /// or a composite FIGI; a FIGI follows the security through renames, such
    /// as FB (from 2012-05-18) becoming META (from 2022-06-09).
    pub async fn ticker_changes(&self, id: &str) -> Result<Vec<crate::TickerChange>> {
        let id = crate::kit::common::validate_symbol(id)?;
        self.providers
            .fetch(Capability::DISCOVERY, |p| {
                let p = Arc::clone(p);
                async move {
                    p.as_discovery()
                        .ok_or_else(|| p.not_supported(crate::Operation::TickerChanges))?
                        .fetch_ticker_changes(id)
                        .await
                }
            })
            .await
    }

    /// Fetch open-ended stock-type codes for a market locale, such as us.
    pub async fn stock_types(&self, locale: &str) -> Result<Vec<crate::StockType>> {
        self.providers
            .fetch(Capability::DISCOVERY, |p| {
                let p = Arc::clone(p);
                async move {
                    p.as_discovery()
                        .ok_or_else(|| p.not_supported(crate::Operation::StockTypes))?
                        .fetch_stock_types(locale)
                        .await
                }
            })
            .await
    }
    /// Search the configured providers' symbol universe.
    ///
    /// Results are cached per `(query, limit)` pair.
    ///
    /// # Errors
    ///
    /// Returns [`FinanceError::InvalidParameter`](crate::error::FinanceError::InvalidParameter)
    /// for a blank `query` or a zero `limit`, before the cache or any request.
    pub async fn search(&self, query: &str, limit: u32) -> Result<Vec<SymbolMatch>> {
        if query.trim().is_empty() {
            return Err(crate::error::FinanceError::invalid_parameter(
                "query",
                "must not be blank",
            ));
        }
        if limit == 0 {
            return Err(crate::error::FinanceError::invalid_parameter(
                "limit",
                "must be at least 1",
            ));
        }
        let key = format!("{query}\u{1f}{limit}");
        let providers = Arc::clone(&self.providers);
        let query = query.to_string();
        self.cache
            .get_or_try(key, move || async move {
                providers
                    .fetch(Capability::DISCOVERY, move |p| {
                        let query = query.clone();
                        let p = p.clone();
                        async move {
                            p.as_discovery()
                                .ok_or_else(|| {
                                    p.not_supported(crate::providers::Operation::SymbolSearch)
                                })?
                                .fetch_symbol_search(&query, limit)
                                .await
                        }
                    })
                    .await
            })
            .await
    }

    /// Fetch detailed reference data for one symbol.
    pub async fn details(&self, symbol: &str) -> Result<SymbolDetails> {
        let symbol = crate::kit::common::validate_symbol(symbol)?.to_string();
        let providers = Arc::clone(&self.providers);
        let key = symbol.clone();
        self.details_cache
            .get_or_try(key, move || async move {
                providers
                    .fetch(Capability::DISCOVERY, move |p| {
                        let symbol = symbol.clone();
                        let p = p.clone();
                        async move {
                            p.as_discovery()
                                .ok_or_else(|| {
                                    p.not_supported(crate::providers::Operation::SymbolDetails)
                                })?
                                .fetch_symbol_details(&symbol)
                                .await
                        }
                    })
                    .await
            })
            .await
    }

    /// Fetch the tradable exchange listing.
    pub async fn exchanges(&self) -> Result<Vec<ExchangeInfo>> {
        dispatch_via!(
            self,
            DISCOVERY,
            as_discovery,
            Exchanges,
            fetch_exchanges,
            []
        )
    }

    /// Fetch the providers' whole listed-security universe.
    ///
    /// [`ListingStatus::Delisted`](crate::ListingStatus::Delisted) asks for
    /// delisted securities instead. This is an unfiltered dump (expect
    /// thousands of rows in one response), so prefer [`search`](Self::search)
    /// when you have a query. Cached per status. EDGAR serves
    /// `ListingStatus::Active` keylessly from SEC's bulk ticker files (no
    /// exchange-listing history, so `ListingStatus::Delisted` isn't supported
    /// there). Alpha Vantage and FMP serve both. FMP's active list includes
    /// global instruments; callers must filter their intended stock universe.
    /// FMP delisted listings are the first 100 rows, with IPO and delisting
    /// dates; page through the rest with
    /// [`delisted_stocks_page`](Self::delisted_stocks_page).
    pub async fn listing_status(&self, status: crate::ListingStatus) -> Result<Vec<SymbolMatch>> {
        let providers = Arc::clone(&self.providers);
        let active = status == crate::ListingStatus::Active;
        self.cache
            .get_or_try(
                format!("listing_status\u{1f}{active}"),
                move || async move {
                    providers
                        .fetch(Capability::DISCOVERY, move |p| {
                            let p = p.clone();
                            async move {
                                p.as_discovery()
                                    .ok_or_else(|| {
                                        p.not_supported(crate::providers::Operation::ListingStatus)
                                    })?
                                    .fetch_listing_status(status)
                                    .await
                            }
                        })
                        .await
                },
            )
            .await
    }

    /// Run a screener query over the providers' universe.
    ///
    /// Not cached: screen criteria are open-ended and results are
    /// price-sensitive, so every call fetches fresh.
    pub async fn screener(&self, filters: &ScreenCriteria) -> Result<ScreenResults> {
        let filters = filters.clone();
        dispatch_via!(
            self,
            DISCOVERY,
            as_discovery,
            Screener,
            fetch_screener,
            [filters],
            &filters
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::FinanceError;
    use crate::providers::{Fetch, ProviderSet, Routes};

    #[tokio::test]
    async fn search_rejects_a_zero_limit_and_a_blank_query() {
        let providers = ProviderSet::new(Vec::new(), Routes::new(Fetch::Sequential));
        let discovery = Discovery::with_providers(Arc::new(providers));
        for (query, limit, param) in [("apple", 0, "limit"), ("  ", 5, "query")] {
            let err = discovery.search(query, limit).await.unwrap_err();
            assert!(
                matches!(&err, FinanceError::InvalidParameter { param: p, .. } if p == param),
                "{query:?} {limit}: {err}"
            );
        }
    }

    #[tokio::test]
    async fn symbol_lookups_refuse_a_blank_symbol() {
        let providers = ProviderSet::new(Vec::new(), Routes::new(Fetch::Sequential));
        let discovery = Discovery::with_providers(Arc::new(providers));
        let date = NaiveDate::from_ymd_opt(2024, 1, 2).unwrap();
        for symbol in ["", "  ", ".", ".."] {
            let results = [
                discovery.details(symbol).await.map(|_| ()),
                discovery.details_at(symbol, date).await.map(|_| ()),
                discovery.ticker_changes(symbol).await.map(|_| ()),
            ];
            for result in results {
                assert!(
                    matches!(&result, Err(FinanceError::InvalidParameter { param, .. }) if param == "symbol"),
                    "{symbol:?}: {result:?}"
                );
            }
        }
    }
}

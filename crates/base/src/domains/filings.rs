//! SEC filing query handle.
//!
//! Created via `Providers::filings`. Always
//! available, backed by EDGAR (keyless) with optional Massive fallback.

use crate::error::Result;

domain_handle! {
    /// SEC filing data backed by configured data providers.
    pub struct Filings { symbol, symbol }
    cache: crate::models::filings::ProviderFilings
}

impl Filings {
    /// Fetch SEC filings for this symbol.
    pub async fn get(&self) -> Result<crate::models::filings::ProviderFilings> {
        let symbol = crate::kit::common::validated_symbol(&self.symbol)?;
        fetch_via!(symbol: symbol, self, FILINGS, as_filings, Filings, fetch_filings)
    }

    /// Fetch the sectioned text of one filing by accession number via the
    /// FILINGS route. Not cached.
    pub async fn sections(
        &self,
        accession_number: &str,
        form: crate::models::filings::FilingSectionForm,
    ) -> Result<Vec<crate::models::filings::FilingSection>> {
        let symbol = crate::kit::common::validate_symbol(&self.symbol)?.to_string();
        let accession = accession_number.to_string();
        self.providers
            .fetch(crate::providers::Capability::FILINGS, move |p| {
                let symbol = symbol.clone();
                let accession = accession.clone();
                let p = p.clone();
                async move {
                    p.as_filings()
                        .ok_or_else(|| {
                            p.not_supported(crate::providers::Operation::FilingSections)
                        })?
                        .fetch_filing_sections_for(&symbol, &accession, form)
                        .await
                }
            })
            .await
    }

    /// Full-text search over this filer's filings via the FILINGS route
    /// (currently EDGAR only). Not cached.
    ///
    /// The handle's symbol scopes the search unless `filters` already names a
    /// filer identifier; the routed provider resolves it however its own index
    /// requires. Use [`search_all`](Self::search_all) to search every filer.
    /// A blank `query` fails with
    /// [`InvalidParameter`](crate::error::FinanceError::InvalidParameter)
    /// before any request, here and in `search_all`.
    pub async fn search(
        &self,
        query: &str,
        filters: &crate::models::filings::FilingSearchFilters,
    ) -> Result<Vec<crate::models::filings::FilingSearchHit>> {
        let symbol = match filters.cik {
            Some(_) => self.symbol().trim(),
            None => crate::kit::common::validate_symbol(&self.symbol)?,
        };
        self.dispatch_search(Some(symbol.to_string()), query, filters)
            .await
    }

    /// Full-text search across every filer via the FILINGS route (currently
    /// EDGAR only). Not cached.
    ///
    /// Searches filing *text*, so it answers "which filings mention this"
    /// rather than "what has this company filed", the query shape
    /// [`get`](Self::get) cannot express.
    pub async fn search_all(
        &self,
        query: &str,
        filters: &crate::models::filings::FilingSearchFilters,
    ) -> Result<Vec<crate::models::filings::FilingSearchHit>> {
        self.dispatch_search(None, query, filters).await
    }

    async fn dispatch_search(
        &self,
        symbol: Option<String>,
        query: &str,
        filters: &crate::models::filings::FilingSearchFilters,
    ) -> Result<Vec<crate::models::filings::FilingSearchHit>> {
        if query.trim().is_empty() {
            return Err(crate::error::FinanceError::invalid_parameter(
                "query",
                "must not be blank",
            ));
        }
        let query = query.to_string();
        let filters = std::sync::Arc::new(filters.clone());
        self.providers
            .fetch(crate::providers::Capability::FILINGS, move |p| {
                let symbol = symbol.clone();
                let query = query.clone();
                let filters = std::sync::Arc::clone(&filters);
                let p = p.clone();
                async move {
                    p.as_filings()
                        .ok_or_else(|| p.not_supported(crate::providers::Operation::FilingSearch))?
                        .fetch_filing_search(symbol.as_deref(), &query, &filters)
                        .await
                }
            })
            .await
    }

    /// Insider transactions for this issuer via the FILINGS route (EDGAR
    /// parses Forms 3/4/5 directly; Alpha Vantage and FMP are coarser
    /// fallbacks with no accession number or form type).
    ///
    /// `limit` caps how many *filings* are read on EDGAR, not how many
    /// transactions come back. One Form 4 can report several lines, and a
    /// filing in which this company is the reporting owner of another
    /// issuer's stock counts against `limit` but yields no rows. Each EDGAR
    /// filing costs two extra requests, so keep it modest. Not cached.
    ///
    /// # Errors
    ///
    /// Returns [`FinanceError::InvalidParameter`](crate::error::FinanceError::InvalidParameter)
    /// when `limit` is zero.
    pub async fn insider_trades(
        &self,
        limit: u32,
    ) -> Result<Vec<crate::models::filings::InsiderTrade>> {
        if limit == 0 {
            return Err(crate::error::FinanceError::invalid_parameter(
                "limit",
                "must be at least 1",
            ));
        }
        let symbol = crate::kit::common::validate_symbol(&self.symbol)?.to_string();
        self.providers
            .fetch(crate::providers::Capability::FILINGS, move |p| {
                let symbol = symbol.clone();
                let p = p.clone();
                async move {
                    p.as_filings()
                        .ok_or_else(|| p.not_supported(crate::providers::Operation::InsiderTrades))?
                        .fetch_insider_trades(&symbol, limit)
                        .await
                }
            })
            .await
    }

    /// The latest 13F-HR information table filed by this symbol's CIK, via the
    /// FILINGS route (currently EDGAR only).
    ///
    /// The handle's symbol identifies the *filer*, so this is only meaningful
    /// for listed institutional managers (e.g. `BRK-B`). An issuer that files
    /// no 13F errors rather than returning an empty list. Not cached.
    pub async fn institutional_holdings(
        &self,
    ) -> Result<Vec<crate::models::filings::InstitutionalHolding>> {
        let symbol = crate::kit::common::validate_symbol(&self.symbol)?.to_string();
        self.providers
            .fetch(crate::providers::Capability::FILINGS, move |p| {
                let symbol = symbol.clone();
                let p = p.clone();
                async move {
                    p.as_filings()
                        .ok_or_else(|| {
                            p.not_supported(crate::providers::Operation::InstitutionalHoldings)
                        })?
                        .fetch_institutional_holdings(&symbol)
                        .await
                }
            })
            .await
    }

    /// Fetch risk factors extracted from this symbol's SEC filings via the
    /// FILINGS route. Not cached.
    pub async fn risk_factors(&self) -> Result<Vec<crate::models::filings::RiskFactor>> {
        let symbol = crate::kit::common::validate_symbol(&self.symbol)?.to_string();
        self.providers
            .fetch(crate::providers::Capability::FILINGS, move |p| {
                let symbol = symbol.clone();
                let p = p.clone();
                async move {
                    p.as_filings()
                        .ok_or_else(|| p.not_supported(crate::providers::Operation::RiskFactors))?
                        .fetch_risk_factors(&symbol)
                        .await
                }
            })
            .await
    }

    /// Congressional (House and Senate) stock-trade disclosures naming this
    /// symbol, via the FILINGS route (FMP, falling back to keyless House and
    /// Senate PTR disclosures). Not cached.
    pub async fn congressional_trades(
        &self,
    ) -> Result<Vec<crate::models::filings::CongressionalTrade>> {
        let symbol = crate::kit::common::validate_symbol(&self.symbol)?.to_string();
        self.providers
            .fetch(crate::providers::Capability::FILINGS, move |p| {
                let symbol = symbol.clone();
                let p = p.clone();
                async move {
                    p.as_filings()
                        .ok_or_else(|| {
                            p.not_supported(crate::providers::Operation::CongressionalTrades)
                        })?
                        .fetch_congressional_trades(&symbol)
                        .await
                }
            })
            .await
    }

    /// SEC fails-to-deliver data for this symbol, via the FILINGS route
    /// (FMP, or keyless EDGAR when FMP isn't routed). Not cached.
    ///
    /// A symbol that is blank, `.` or `..` once trimmed is an
    /// [`InvalidParameter`](crate::error::FinanceError::InvalidParameter) error,
    /// returned before any request.
    pub async fn fails_to_deliver(&self) -> Result<Vec<crate::models::filings::FailToDeliver>> {
        let trimmed = self.symbol().trim();
        if trimmed.is_empty() || matches!(trimmed, "." | "..") {
            return Err(crate::error::FinanceError::invalid_parameter(
                "symbol",
                format!("`{trimmed}` is not a symbol"),
            ));
        }
        let symbol = trimmed.to_string();
        self.providers
            .fetch(crate::providers::Capability::FILINGS, move |p| {
                let symbol = symbol.clone();
                let p = p.clone();
                async move {
                    p.as_filings()
                        .ok_or_else(|| {
                            p.not_supported(crate::providers::Operation::FailsToDeliver)
                        })?
                        .fetch_fails_to_deliver(&symbol)
                        .await
                }
            })
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::FinanceError;
    use crate::providers::{Fetch, ProviderSet, Routes};

    #[tokio::test]
    async fn zero_insider_trades_are_rejected() {
        let providers = ProviderSet::new(Vec::new(), Routes::new(Fetch::Sequential));
        let filings = Filings::with_providers("AAPL".into(), std::sync::Arc::new(providers));
        let err = filings.insider_trades(0).await.unwrap_err();
        assert!(
            matches!(&err, FinanceError::InvalidParameter { param, .. } if param == "limit"),
            "{err}"
        );
    }

    #[tokio::test]
    async fn symbol_lookups_refuse_a_blank_symbol() {
        use crate::models::filings::{FilingSearchFilters, FilingSectionForm};

        for symbol in ["", "  ", ".", ".."] {
            let providers = ProviderSet::new(Vec::new(), Routes::new(Fetch::Sequential));
            let filings = Filings::with_providers(symbol.into(), std::sync::Arc::new(providers));
            let filters = FilingSearchFilters::default();
            let errors = [
                filings.get().await.map(|_| ()),
                filings.search("revenue", &filters).await.map(|_| ()),
                filings.congressional_trades().await.map(|_| ()),
                filings.risk_factors().await.map(|_| ()),
                filings.institutional_holdings().await.map(|_| ()),
                filings.insider_trades(5).await.map(|_| ()),
                filings
                    .sections("0000320193-24-000123", FilingSectionForm::TenK)
                    .await
                    .map(|_| ()),
            ];
            for result in errors {
                assert!(
                    matches!(&result, Err(FinanceError::InvalidParameter { param, .. }) if param == "symbol"),
                    "{symbol:?}: {result:?}"
                );
            }
        }
    }

    #[tokio::test]
    async fn search_refuses_a_blank_query() {
        let providers = ProviderSet::new(Vec::new(), Routes::new(Fetch::Sequential));
        let filings = Filings::with_providers("AAPL".into(), std::sync::Arc::new(providers));
        let filters = crate::models::filings::FilingSearchFilters::default();
        for result in [
            filings.search("  ", &filters).await,
            filings.search_all("", &filters).await,
        ] {
            assert!(
                matches!(&result, Err(FinanceError::InvalidParameter { param, .. }) if param == "query"),
                "{result:?}"
            );
        }
    }

    #[tokio::test]
    async fn search_by_cik_needs_no_handle_symbol() {
        let providers = ProviderSet::new(Vec::new(), Routes::new(Fetch::Sequential));
        let filings = Filings::with_providers(" ".into(), std::sync::Arc::new(providers));
        let filters = crate::models::filings::FilingSearchFilters::default().cik(320193);

        let result = filings.search("revenue", &filters).await;

        assert!(
            matches!(&result, Err(FinanceError::NoProviderAvailable { .. })),
            "{result:?}"
        );
    }

    #[tokio::test]
    async fn fails_to_deliver_refuses_a_blank_symbol() {
        use crate::providers::mock::{CountingProvider, provider_set};

        for symbol in ["", "  ", ".", ".."] {
            let filings =
                Filings::with_providers(symbol.into(), provider_set(CountingProvider::new()));
            let err = filings.fails_to_deliver().await.unwrap_err();
            assert!(
                matches!(&err, crate::error::FinanceError::InvalidParameter { param, .. } if param == "symbol"),
                "{symbol:?}: {err:?}"
            );
        }
    }
}

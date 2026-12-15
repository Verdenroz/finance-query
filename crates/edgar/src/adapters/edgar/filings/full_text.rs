//! EDGAR full-text search (EFTS) mapped onto the routed FILINGS capability.
//!
//! EFTS indexes filing *text* across every filer, so it answers a different
//! question from the per-CIK submissions endpoint: "which filings mention X"
//! rather than "what has this company filed".

use crate::adapters::edgar::build_client;
use finance_query_base::error::Result;
use finance_query_base::models::filings::{FilingSearchFilters, FilingSearchHit};

/// EFTS refuses page sizes above 100.
const MAX_SIZE: u32 = 100;

/// Run a full-text search over EDGAR filings and return canonical hits.
///
/// `symbol` scopes the search to one filer. EFTS is keyed by CIK, so resolving
/// it is EDGAR's own business. The routed handle never sees the identifier.
pub async fn fetch_filing_search_response(
    symbol: Option<&str>,
    query: &str,
    filters: &FilingSearchFilters,
) -> Result<Vec<FilingSearchHit>> {
    let client = build_client()?;
    let mut filters = filters.clone();
    filters.limit = filters.limit.map(|l| l.min(MAX_SIZE));
    if let (None, Some(sym)) = (&filters.cik, symbol) {
        filters.cik = Some(client.resolve_cik(sym).await?);
    }

    Ok(client.search(query, &filters).await?.hits)
}

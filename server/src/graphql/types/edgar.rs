//! GraphQL types for EDGAR company facts (XBRL), submissions, and search.

use crate::graphql::pagination::{self, GqlPageInfo, Page};
use async_graphql::{ComplexObject, Result, SimpleObject};
use serde::Deserialize;

// ── Company Facts (XBRL) ───────────────────────────────────────────────────

/// A single XBRL fact concept with its data points.
#[derive(SimpleObject, Debug, Clone, serde::Serialize)]
#[graphql(rename_fields = "camelCase", complex)]
#[serde(rename_all = "camelCase")]
pub struct GqlFactConcept {
    pub concept: String,
    pub label: Option<String>,
    pub description: Option<String>,
    pub taxonomy: String,
    pub unit: String,
    #[graphql(skip)]
    pub data_points: Vec<GqlFactDataPoint>,
}

#[ComplexObject(rename_fields = "camelCase")]
impl GqlFactConcept {
    /// Reported data points for this concept.
    async fn data_points(
        &self,
        #[graphql(desc = "Max data points to return; omitted = every matching point in one page")]
        first: Option<i32>,
        #[graphql(desc = "Opaque continuation cursor from a previous page's endCursor")]
        after: Option<String>,
    ) -> Result<Page<GqlFactDataPoint>> {
        pagination::paginate(&self.data_points, first, after).await
    }
}

#[derive(SimpleObject, Debug, Clone, serde::Serialize)]
#[graphql(rename_fields = "camelCase")]
pub struct GqlFactDataPoint {
    pub start: Option<String>,
    pub end: Option<String>,
    pub val: Option<f64>,
    pub accn: Option<String>,
    pub fy: Option<i32>,
    pub fp: Option<String>,
    pub form: Option<String>,
    pub filed: Option<String>,
    pub frame: Option<String>,
}

// ── Submissions ────────────────────────────────────────────────────────────

#[derive(SimpleObject, Debug, Clone, serde::Serialize)]
#[graphql(rename_fields = "camelCase", complex)]
#[serde(rename_all = "camelCase")]
pub struct GqlEdgarSubmissions {
    pub cik: Option<String>,
    pub name: Option<String>,
    pub tickers: Vec<String>,
    pub exchanges: Vec<String>,
    pub sic: Option<String>,
    pub sic_description: Option<String>,
    pub fiscal_year_end: Option<String>,
    pub category: Option<String>,
    pub ein: Option<String>,
    pub entity_type: Option<String>,
    pub state_of_incorporation: Option<String>,
    pub website: Option<String>,
    pub insider_transaction_for_owner_exists: Option<bool>,
    pub insider_transaction_for_issuer_exists: Option<bool>,
    #[graphql(skip)]
    pub filings: Vec<GqlEdgarFiling>,
}

#[ComplexObject(rename_fields = "camelCase")]
impl GqlEdgarSubmissions {
    /// Filing history. Can be large (hundreds+ of filings for established
    /// companies). Paginated.
    async fn filings(
        &self,
        #[graphql(desc = "Max filings to return; omitted = every matching filing in one page")]
        first: Option<i32>,
        #[graphql(desc = "Opaque continuation cursor from a previous page's endCursor")]
        after: Option<String>,
    ) -> Result<Page<GqlEdgarFiling>> {
        pagination::paginate(&self.filings, first, after).await
    }
}

#[derive(SimpleObject, Debug, Clone, serde::Serialize)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase")]
pub struct GqlEdgarFiling {
    pub accession_number: String,
    pub filing_date: Option<String>,
    pub report_date: Option<String>,
    pub form: String,
    pub size: Option<i64>,
    pub primary_document: Option<String>,
    pub primary_doc_description: Option<String>,
}

// ── Search ─────────────────────────────────────────────────────────────────

#[derive(SimpleObject, Debug, Clone, serde::Serialize)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase")]
pub struct GqlEdgarSearchResults {
    pub total_hits: Option<i64>,
    pub hits: Vec<GqlEdgarSearchHit>,
    pub page_info: Option<GqlPageInfo>,
}

#[derive(SimpleObject, Debug, Clone, serde::Serialize)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase")]
pub struct GqlEdgarSearchHit {
    pub file_date: Option<String>,
    pub form: Option<String>,
    pub adsh: Option<String>,
    pub display_names: Vec<String>,
    pub ciks: Vec<String>,
}

// ── CIK resolution ──────────────────────────────────────────────────────────

/// Result of resolving a ticker symbol to its SEC CIK number.
#[derive(SimpleObject, Deserialize, Debug, Clone)]
#[graphql(rename_fields = "camelCase")]
pub struct GqlEdgarCik {
    pub symbol: String,
    pub cik: u64,
}

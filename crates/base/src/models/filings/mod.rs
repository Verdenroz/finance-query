//! SEC EDGAR data models.
//!
//! Models for EDGAR API responses including filing history (submissions),
//! structured XBRL financial data (company facts), and full-text search results.

mod cik;
mod company_facts;
mod enums;
pub mod filing_index;
mod full_text;
mod ownership;
mod provider;
mod search;
mod sections;
mod submissions;

pub use cik::CikEntry;
pub use company_facts::{CompanyFacts, FactConcept, FactUnit, FactsByTaxonomy};
pub use enums::{AcquiredDisposed, Chamber, ShareType, TradeType, TransactionCode};
pub use filing_index::EdgarFilingIndex;
pub use full_text::{FilingSearchFilters, FilingSearchHit};
pub use ownership::{CongressionalTrade, FailToDeliver, InsiderTrade, InstitutionalHolding};
pub use provider::{ProviderFiling, ProviderFilings};
pub use search::{
    EdgarSearchHit, EdgarSearchHitsContainer, EdgarSearchResults, EdgarSearchSource,
    EdgarSearchTotal,
};
pub use sections::{FilingSection, FilingSectionForm, RiskFactor};
pub use submissions::{
    EdgarFiling, EdgarFilingFile, EdgarFilingRecent, EdgarFilings, EdgarSubmissions,
};

#[cfg(all(test, feature = "dataframe"))]
mod dataframe_tests;

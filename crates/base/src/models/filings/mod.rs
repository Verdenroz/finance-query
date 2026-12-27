//! SEC EDGAR data models.
//!
//! Models for EDGAR API responses including filing history (submissions),
//! structured XBRL financial data (company facts), and full-text search results.

mod company_facts;
mod enums;
pub mod filing_index;
mod full_text;
mod ownership;
mod provider;
mod sections;
mod submissions;

pub use company_facts::{CompanyFacts, FactConcept, FactUnit, FactsByTaxonomy};
pub use enums::{AcquiredDisposed, Chamber, ShareType, TradeType, TransactionCode};
pub use filing_index::EdgarFilingIndex;
pub use full_text::{FilingSearchFilters, FilingSearchHit, FilingSearchResults};
pub use ownership::{
    CongressionalTrade, FailToDeliver, InsiderHolding, InsiderStatement, InsiderTrade,
    InstitutionalHolding, ReportingOwner,
};
pub use provider::{ProviderFiling, ProviderFilings};
pub use sections::{FilingSection, FilingSectionForm, RiskFactor};
pub use submissions::{EdgarFiling, EdgarFilingFile, EdgarFilings, EdgarSubmissions};

#[cfg(all(test, feature = "dataframe"))]
mod dataframe_tests;

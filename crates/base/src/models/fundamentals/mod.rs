//! Fundamental financial statement models.
//!
//! Contains data structures for Yahoo Finance's fundamentals-timeseries endpoint
//! and key financial metrics from quoteSummary.

// FinancialStatement (timeseries endpoint)
mod response;
pub use response::FinancialStatement;

// Short interest / short volume / share float (provider-routed)
mod short_activity;
pub use short_activity::{ShareFloat, ShortInterest, ShortVolume};

// Aggregated analyst consensus (provider-routed)
mod consensus;
pub use consensus::{PriceTargetConsensus, PriceTargetSummary, RatingConsensus};

// Trailing-twelve-month snapshots (provider-routed)
mod ttm;
pub use ttm::{FinancialRatiosTtm, KeyMetricsTtm};

// ETF profile and holdings (provider-routed)
mod etf;
pub use etf::{EtfCountryWeighting, EtfHolding, EtfProfile, EtfSectorWeighting};

// Earnings-surprise history (provider-routed)
mod earnings_surprise;
pub use earnings_surprise::EarningsSurprise;

// Raw per-analyst grade-action history (provider-routed)
mod grading_history;
pub use grading_history::GradingAction;

// Company identity/classification profile (provider-routed)
mod company_profile;
pub use company_profile::CompanyProfile;

// Analyst estimates and recommendation counts (provider-routed)
#[cfg(feature = "fmp")]
mod analyst_estimate;
#[cfg(feature = "fmp")]
mod analyst_recommendation;
#[cfg(feature = "fmp")]
pub use analyst_estimate::AnalystEstimate;
#[cfg(feature = "fmp")]
pub use analyst_recommendation::AnalystRecommendation;

// quoteSummary modules (canonical home, re-exported from quote/ for backward compat)
pub mod balance_sheet_history;
pub mod cashflow_statement_history;
pub mod default_key_statistics;
pub mod financial_data;
pub mod income_statement_history;
pub mod summary_detail;

pub use balance_sheet_history::{BalanceSheetHistory, BalanceSheetHistoryQuarterly};
pub use cashflow_statement_history::{CashflowStatementHistory, CashflowStatementHistoryQuarterly};
pub use default_key_statistics::DefaultKeyStatistics;
pub use financial_data::FinancialData;
pub use income_statement_history::{IncomeStatementHistory, IncomeStatementHistoryQuarterly};
pub use summary_detail::SummaryDetail;

#[cfg(all(test, feature = "dataframe"))]
mod dataframe_tests;

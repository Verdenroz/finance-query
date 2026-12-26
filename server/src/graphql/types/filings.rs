//! GraphQL types for congressional trading (FMP, falling back to keyless
//! House disclosures) and fails-to-deliver disclosures, distinct from
//! Yahoo's `insiderTransactions`/`secFilings` and SEC EDGAR.

use async_graphql::{Enum, SimpleObject};
use serde::Deserialize;

/// Which filing form to fetch sectioned text for.
#[derive(Enum, Copy, Clone, Eq, PartialEq, Debug)]
pub enum GqlFilingSectionForm {
    TenK,
    TenQ,
    EightK,
}

impl From<GqlFilingSectionForm> for finance_query::FilingSectionForm {
    fn from(v: GqlFilingSectionForm) -> Self {
        match v {
            GqlFilingSectionForm::TenK => finance_query::FilingSectionForm::TenK,
            GqlFilingSectionForm::TenQ => finance_query::FilingSectionForm::TenQ,
            GqlFilingSectionForm::EightK => finance_query::FilingSectionForm::EightK,
        }
    }
}

/// Mirrors `finance_query::FilingSection`.
#[derive(SimpleObject, Deserialize, Debug, Clone, Default)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase", default)]
pub struct GqlFilingSection {
    pub section: Option<String>,
    pub content: Option<String>,
}

/// Mirrors `finance_query::RiskFactor`.
#[derive(SimpleObject, Deserialize, Debug, Clone, Default)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase", default)]
pub struct GqlRiskFactor {
    pub title: Option<String>,
    pub text: Option<String>,
    pub category: Option<String>,
    pub filing_date: Option<String>,
}

/// Mirrors `finance_query::CongressionalTrade`.
#[derive(SimpleObject, Deserialize, Debug, Clone, Default)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase", default)]
pub struct GqlCongressionalTrade {
    pub symbol: Option<String>,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub office: Option<String>,
    pub chamber: Option<String>,
    pub district: Option<String>,
    pub trade_type: Option<String>,
    pub amount: Option<String>,
    pub amount_low: Option<f64>,
    pub amount_high: Option<f64>,
    pub asset_description: Option<String>,
    pub transaction_date: Option<String>,
    pub disclosure_date: Option<String>,
    pub link: Option<String>,
}

/// Mirrors `finance_query::FailToDeliver`.
#[derive(SimpleObject, Deserialize, Debug, Clone, Default)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase", default)]
pub struct GqlFailToDeliver {
    pub symbol: Option<String>,
    pub date: Option<String>,
    pub quantity: Option<f64>,
    pub price: Option<f64>,
    pub name: Option<String>,
    pub description: Option<String>,
}

//! GraphQL type for risk analytics.

use async_graphql::SimpleObject;
use serde::Deserialize;

/// Risk/performance summary for a symbol.
///
/// Mirrors `finance_query::risk::RiskSummary`, which has no serde rename of
/// its own (its JSON keys are plain snake_case matching its Rust field
/// names) — so this type must NOT rename for deserialization either, even
/// though the GraphQL-facing field names are camelCase.
#[derive(SimpleObject, Deserialize, Debug, Clone)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase")]
pub struct GqlRiskSummary {
    pub var_95: f64,
    pub var_99: f64,
    pub parametric_var_95: f64,
    pub cvar_95: f64,
    pub cvar_99: f64,
    pub parametric_cvar_95: f64,
    pub omega: f64,
    pub kelly: f64,
    pub sharpe: Option<f64>,
    pub sortino: Option<f64>,
    pub calmar: Option<f64>,
    pub beta: Option<f64>,
    pub max_drawdown: f64,
    pub max_drawdown_recovery_periods: Option<f64>,
    pub ulcer_index: f64,
    pub information_ratio: Option<f64>,
    pub tracking_error: Option<f64>,
}

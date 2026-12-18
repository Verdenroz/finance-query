//! GraphQL type for risk analytics.

use async_graphql::SimpleObject;
use serde::Deserialize;

/// Risk/performance summary for a symbol.
///
/// Mirrors `finance_query::risk::RiskSummary`.
#[derive(SimpleObject, Deserialize, Debug, Clone)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase")]
pub struct GqlRiskSummary {
    pub var_95: Option<f64>,
    pub var_99: Option<f64>,
    pub parametric_var_95: Option<f64>,
    pub cvar_95: Option<f64>,
    pub cvar_99: Option<f64>,
    pub parametric_cvar_95: Option<f64>,
    pub omega_ratio: Option<f64>,
    pub kelly_criterion: Option<f64>,
    pub sharpe_ratio: Option<f64>,
    pub sortino_ratio: Option<f64>,
    pub calmar_ratio: Option<f64>,
    pub beta: Option<f64>,
    pub max_drawdown: f64,
    pub max_drawdown_recovery_periods: Option<f64>,
    pub ulcer_index_percent: f64,
    pub information_ratio: Option<f64>,
    pub tracking_error: Option<f64>,
}

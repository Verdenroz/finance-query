//! Provider-specific FMP operations, re-exported as `finance_query::fmp::<name>`.

use crate::adapters::fmp::fundamentals::estimates as raw_estimates;
use finance_query_base::Frequency;
use finance_query_base::error::Result;
use finance_query_base::models::fundamentals::{AnalystEstimate, AnalystRecommendation};

/// Fetch analyst estimates for a symbol.
pub async fn analyst_estimates(symbol: &str, frequency: Frequency) -> Result<Vec<AnalystEstimate>> {
    let estimates = raw_estimates::analyst_estimates(symbol, frequency.try_into()?, 4).await?;
    Ok(estimates.into_iter().map(Into::into).collect())
}

/// Fetch analyst stock recommendations for a symbol.
pub async fn analyst_recommendations(symbol: &str) -> Result<Vec<AnalystRecommendation>> {
    let recommendations = raw_estimates::analyst_recommendations(symbol).await?;
    Ok(recommendations.into_iter().map(Into::into).collect())
}

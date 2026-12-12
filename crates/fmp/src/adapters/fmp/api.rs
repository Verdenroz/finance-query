//! Provider-specific FMP operations, re-exported as `finance_query::fmp::<name>`.

use crate::adapters::fmp::corporate::insider_trading as raw_insider;
use crate::adapters::fmp::fundamentals::estimates as raw_estimates;
use finance_query_base::Frequency;
use finance_query_base::error::Result;
use finance_query_base::models::corporate::insider_trade::FmpInsiderTransaction;
use finance_query_base::models::fundamentals::{AnalystEstimate, AnalystRecommendation};

/// Fetch insider trading transactions for a symbol.
pub async fn insider_trading(symbol: &str, limit: u32) -> Result<Vec<FmpInsiderTransaction>> {
    let trades = raw_insider::insider_trading(symbol, limit).await?;
    Ok(trades.into_iter().map(Into::into).collect())
}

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

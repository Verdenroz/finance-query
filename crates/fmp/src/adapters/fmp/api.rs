//! Provider-specific FMP operations, re-exported as `finance_query::fmp::<name>`.

use crate::adapters::fmp::fundamentals::estimates as raw_estimates;
use finance_query_base::Frequency;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::models::fundamentals::{AnalystEstimate, AnalystRecommendation};

/// Fetch up to `limit` analyst estimates for a symbol, one per annual or
/// quarterly period.
///
/// # Errors
///
/// Returns [`FinanceError::InvalidParameter`] when `limit` is 0.
pub async fn analyst_estimates(
    symbol: &str,
    frequency: Frequency,
    limit: u32,
) -> Result<Vec<AnalystEstimate>> {
    if limit == 0 {
        return Err(FinanceError::invalid_parameter(
            "limit",
            "must be at least 1",
        ));
    }
    let estimates = raw_estimates::analyst_estimates(symbol, frequency.try_into()?, limit).await?;
    Ok(estimates.into_iter().map(Into::into).collect())
}

/// Fetch analyst stock recommendations for a symbol.
pub async fn analyst_recommendations(symbol: &str) -> Result<Vec<AnalystRecommendation>> {
    let recommendations = raw_estimates::analyst_recommendations(symbol).await?;
    Ok(recommendations.into_iter().map(Into::into).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn analyst_estimates_rejects_a_zero_limit() {
        let err = analyst_estimates("AAPL", Frequency::Annual, 0)
            .await
            .unwrap_err();
        assert!(
            matches!(err, FinanceError::InvalidParameter { .. }),
            "{err:?}"
        );
    }
}

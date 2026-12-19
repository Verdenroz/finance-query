//! Economic indicator endpoints: inflation, labor market, treasury yields.

use finance_query_base::init;
use serde::{Deserialize, Serialize};

use finance_query_base::error::{FinanceError, Result};
use finance_query_base::models::economic::{EconomicSeries, MacroObservation};
use finance_query_base::support::common::dates::parse_date;

use super::build_client;
use super::models::PaginatedResponseDTO;

/// Economic data point.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct EconomicDataPointDTO {
    /// Date.
    pub date: Option<String>,
    /// Consumer Price Index.
    pub cpi: Option<f64>,
    /// Year-over-year CPI change.
    pub cpi_year_over_year: Option<f64>,
    /// Core CPI.
    pub cpi_core: Option<f64>,
    /// Personal Consumption Expenditures price index.
    pub pce: Option<f64>,
    /// Core PCE price index.
    pub pce_core: Option<f64>,
    /// One-year modeled inflation expectation.
    pub model_1_year: Option<f64>,
    /// Five-year modeled inflation expectation.
    pub model_5_year: Option<f64>,
    /// Ten-year modeled inflation expectation.
    pub model_10_year: Option<f64>,
    /// Thirty-year modeled inflation expectation.
    pub model_30_year: Option<f64>,
    /// Five-year market breakeven inflation expectation.
    pub market_5_year: Option<f64>,
    /// Ten-year market breakeven inflation expectation.
    pub market_10_year: Option<f64>,
    /// Unemployment rate.
    pub unemployment_rate: Option<f64>,
    /// Labor-force participation rate.
    pub labor_force_participation_rate: Option<f64>,
    /// One-year Treasury yield.
    pub yield_1_year: Option<f64>,
    /// Five-year Treasury yield.
    pub yield_5_year: Option<f64>,
    /// Ten-year Treasury yield.
    pub yield_10_year: Option<f64>,
    /// Thirty-year Treasury yield.
    pub yield_30_year: Option<f64>,
}

/// Fetch inflation data.
pub async fn inflation(
    params: &[(&str, &str)],
) -> Result<PaginatedResponseDTO<EconomicDataPointDTO>> {
    let client = build_client()?;
    client.get("/fed/v1/inflation", params).await
}

/// Fetch inflation expectations.
pub async fn inflation_expectations(
    params: &[(&str, &str)],
) -> Result<PaginatedResponseDTO<EconomicDataPointDTO>> {
    let client = build_client()?;
    client.get("/fed/v1/inflation-expectations", params).await
}

/// Fetch labor market data (unemployment, participation, earnings, job openings).
pub async fn labor_market(
    params: &[(&str, &str)],
) -> Result<PaginatedResponseDTO<EconomicDataPointDTO>> {
    let client = build_client()?;
    client.get("/fed/v1/labor-market", params).await
}

/// Fetch US Treasury yield data.
pub async fn treasury_yields(
    params: &[(&str, &str)],
) -> Result<PaginatedResponseDTO<EconomicDataPointDTO>> {
    let client = build_client()?;
    client.get("/fed/v1/treasury-yields", params).await
}

/// Rows requested per series: Massive's maximum page size.
const SERIES_LIMIT: &str = "50000";

/// Fetch economic series (canonical) by series ID.
pub async fn fetch_economic_series_response(series_id: &str) -> Result<EconomicSeries> {
    // Massive sorts by date ascending and returns 100 rows by default, which is
    // the oldest 100 observations. One request at the 50,000 maximum holds the
    // whole history of every series here (daily Treasury yields since 1962).
    let params: &[(&str, &str)] = &[("limit", SERIES_LIMIT), ("sort", "date.asc")];
    let paginated = match series_id {
        "inflation" => inflation(params).await?,
        "inflation_expectations" => inflation_expectations(params).await?,
        "labor_market" => labor_market(params).await?,
        "treasury_yields" => treasury_yields(params).await?,
        other => {
            return Err(FinanceError::invalid_parameter(
                "series_id",
                format!("Unknown economic series: {other}"),
            ));
        }
    };
    points_to_series(series_id, paginated.results)
}

/// Map economic data points to the canonical [`EconomicSeries`].
fn points_to_series(
    series_id: &str,
    results: Option<Vec<EconomicDataPointDTO>>,
) -> Result<EconomicSeries> {
    let observations = results
        .unwrap_or_default()
        .into_iter()
        .map(|d| {
            let date =
                d.date.as_deref().and_then(parse_date).ok_or_else(|| {
                    FinanceError::response_structure("date", "missing or malformed")
                })?;
            Ok(init!(MacroObservation {
                date,
                value: match series_id {
                    // `cpi` is the index level, not a rate, so it can't stand in
                    // for a missing year-over-year change.
                    "inflation" => d.cpi_year_over_year,
                    "inflation_expectations" => d.market_10_year.or(d.model_10_year),
                    "labor_market" => d.unemployment_rate,
                    "treasury_yields" => d.yield_10_year,
                    _ => None,
                },
            }))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(init!(EconomicSeries {
        series_id: series_id.to_string(),
        title: None,
        units: None,
        frequency: None,
        observations,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_to_series_maps_observations() {
        let points: Vec<EconomicDataPointDTO> = serde_json::from_value(serde_json::json!([
            {"date": "2024-01-01", "cpi_year_over_year": 3.4},
            {"date": "2024-02-01", "cpi": 3.2}
        ]))
        .unwrap();

        let series = points_to_series("inflation", Some(points)).unwrap();
        assert_eq!(series.series_id, "inflation");
        assert_eq!(series.observations.len(), 2);
        assert_eq!(series.observations[0].date.to_string(), "2024-01-01");
        assert_eq!(series.observations[0].value, Some(3.4));
        assert_eq!(
            series.observations[1].value, None,
            "the CPI index level is not a year-over-year rate"
        );
    }

    #[test]
    fn points_to_series_defaults_missing_value() {
        let points: Vec<EconomicDataPointDTO> =
            serde_json::from_value(serde_json::json!([{"date": "2024-01-01"}])).unwrap();
        let series = points_to_series("labor_market", Some(points)).unwrap();
        assert_eq!(series.observations.len(), 1);
        assert_eq!(series.observations[0].value, None);
    }

    #[test]
    fn points_to_series_rejects_a_missing_date() {
        let points: Vec<EconomicDataPointDTO> =
            serde_json::from_value(serde_json::json!([{}])).unwrap();
        assert!(points_to_series("labor_market", Some(points)).is_err());
    }

    #[test]
    fn points_to_series_none_results_yields_empty() {
        let series = points_to_series("treasury_yields", None).unwrap();
        assert!(series.observations.is_empty());
    }

    #[tokio::test]
    async fn fetch_economic_series_rejects_unknown_series_id() {
        let err = fetch_economic_series_response("not-a-series")
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            finance_query_base::error::FinanceError::InvalidParameter { .. }
        ));
    }
}

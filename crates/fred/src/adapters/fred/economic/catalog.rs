//! FRED series discovery (search, category and release browsing) and ALFRED
//! vintages.
//!
//! Without these, a caller has to already know a series id exists. The vintage
//! parameters matter separately: FRED revises macro data, so backtesting a
//! strategy against today's `GDPC1` is look-ahead bias, `as_of` asks for the
//! series as it stood on a past date.

use finance_query_base::init;
use serde::Deserialize;

use crate::adapters::fred::build_client;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::models::economic::{
    EconomicCategory, EconomicRelease, EconomicSeries, EconomicSeriesMatch, MacroObservation,
};
use finance_query_base::support::common::dates::parse_date;

// ============================================================================
// Response types
// ============================================================================

/// `/series/search` and `/series` envelope.
#[derive(Debug, Clone, Deserialize)]
pub struct SeriesSearchResponseDTO {
    /// Matching series. FRED spells the key `seriess` (sic).
    #[serde(default)]
    pub seriess: Vec<SeriesMatchDTO>,
}

/// `/category/children` envelope.
#[derive(Debug, Clone, Deserialize)]
pub struct CategoriesResponseDTO {
    /// Child categories.
    #[serde(default)]
    pub categories: Vec<CategoryDTO>,
}

/// `/releases` envelope.
#[derive(Debug, Clone, Deserialize)]
pub struct ReleasesResponseDTO {
    /// Releases.
    #[serde(default)]
    pub releases: Vec<ReleaseDTO>,
}

/// One series from `/series/search`.
#[derive(Debug, Clone, Deserialize)]
pub struct SeriesMatchDTO {
    /// Series identifier.
    pub id: String,
    /// Human-readable title.
    pub title: Option<String>,
    /// Reporting frequency.
    pub frequency: Option<String>,
    /// Unit of measurement.
    pub units: Option<String>,
    /// Seasonal adjustment description.
    pub seasonal_adjustment: Option<String>,
    /// Date of the earliest observation.
    pub observation_start: Option<String>,
    /// Date of the latest observation.
    pub observation_end: Option<String>,
    /// Popularity score.
    pub popularity: Option<i64>,
    /// Provider notes.
    pub notes: Option<String>,
}

impl From<SeriesMatchDTO> for EconomicSeriesMatch {
    fn from(d: SeriesMatchDTO) -> Self {
        init!(EconomicSeriesMatch {
            id: d.id,
            title: d.title,
            frequency: d.frequency.map(|f| {
                f.split(',')
                    .next()
                    .unwrap_or_default()
                    .parse()
                    .unwrap_or_default()
            }),
            units: d.units,
            seasonal_adjustment: d.seasonal_adjustment,
            observation_start: d.observation_start.as_deref().and_then(parse_date),
            observation_end: d.observation_end.as_deref().and_then(parse_date),
            popularity: d.popularity,
            notes: d.notes,
        })
    }
}

/// One category from `/category/children`.
#[derive(Debug, Clone, Deserialize)]
pub struct CategoryDTO {
    /// Category identifier.
    pub id: i64,
    /// Category name.
    pub name: Option<String>,
    /// Parent category identifier.
    pub parent_id: Option<i64>,
}

impl From<CategoryDTO> for EconomicCategory {
    fn from(d: CategoryDTO) -> Self {
        init!(EconomicCategory {
            id: d.id,
            name: d.name,
            parent_id: d.parent_id,
        })
    }
}

/// One release from `/releases`.
#[derive(Debug, Clone, Deserialize)]
pub struct ReleaseDTO {
    /// Release identifier.
    pub id: i64,
    /// Release name.
    pub name: Option<String>,
    /// Whether the release has a press release.
    pub press_release: Option<bool>,
    /// Link to the release.
    pub link: Option<String>,
}

impl From<ReleaseDTO> for EconomicRelease {
    fn from(d: ReleaseDTO) -> Self {
        init!(EconomicRelease {
            id: d.id,
            name: d.name,
            press_release: d.press_release,
            link: d.link,
        })
    }
}

/// `/series/observations` envelope.
#[derive(Debug, Clone, Deserialize)]
pub struct ObservationsResponseDTO {
    /// Observations.
    #[serde(default)]
    pub observations: Vec<ObservationDTO>,
}

/// One observation. FRED sends values as strings, using `"."` for missing.
#[derive(Debug, Clone, Deserialize)]
pub struct ObservationDTO {
    /// Observation date.
    pub date: String,
    /// Observation value as filed.
    pub value: String,
}

// ============================================================================
// Observation conversion
// ============================================================================

pub(crate) fn to_observations(dto: ObservationsResponseDTO) -> Result<Vec<MacroObservation>> {
    dto.observations
        .into_iter()
        .map(|o| {
            let date = parse_date(&o.date).ok_or_else(|| {
                FinanceError::response_structure(
                    "observations.date",
                    format!("malformed date {:?}", o.date),
                )
            })?;
            Ok(init!(MacroObservation {
                date,
                // "." is FRED's missing marker; anything unparseable is treated the
                // same way rather than dropping the observation's date entirely.
                value: (o.value != ".").then(|| o.value.parse().ok()).flatten(),
            }))
        })
        .collect()
}

// ============================================================================
// Query functions
// ============================================================================

/// FRED's `limit` ceiling on `series/search`.
const MAX_SEARCH_RESULTS: u32 = 1000;

/// Search the FRED series catalog by free text.
pub async fn search(query: &str, limit: u32) -> Result<Vec<EconomicSeriesMatch>> {
    if query.trim().is_empty() {
        return Err(FinanceError::invalid_parameter(
            "query",
            "must not be blank",
        ));
    }
    if !(1..=MAX_SEARCH_RESULTS).contains(&limit) {
        return Err(FinanceError::invalid_parameter(
            "limit",
            format!("FRED serves 1 to {MAX_SEARCH_RESULTS} search results, got {limit}"),
        ));
    }
    let limit = limit.to_string();
    let resp: SeriesSearchResponseDTO = build_client()?
        .get_json(
            "series/search",
            &[
                ("search_text", query),
                ("limit", &limit),
                ("order_by", "popularity"),
                ("sort_order", "desc"),
            ],
        )
        .await?;
    Ok(resp.seriess.into_iter().map(Into::into).collect())
}

/// List the child categories of `parent_id`. FRED's root category is `0`.
pub async fn categories(parent_id: i64) -> Result<Vec<EconomicCategory>> {
    let id = parent_id.to_string();
    let resp: CategoriesResponseDTO = build_client()?
        .get_json("category/children", &[("category_id", &id)])
        .await?;
    Ok(resp.categories.into_iter().map(Into::into).collect())
}

/// List every economic-data release FRED publishes.
pub async fn releases() -> Result<Vec<EconomicRelease>> {
    let resp: ReleasesResponseDTO = build_client()?.get_json("releases", &[]).await?;
    Ok(resp.releases.into_iter().map(Into::into).collect())
}

/// Fetch a series as it stood on `date` (`YYYY-MM-DD`). ALFRED's vintage view.
///
/// Both realtime bounds are pinned to `date` so the response contains exactly
/// the values published as of that day, not a range of revisions.
pub async fn series_as_of(series_id: &str, date: &str) -> Result<EconomicSeries> {
    crate::adapters::fred::check_series_id(series_id)?;
    let resp: ObservationsResponseDTO = build_client()?
        .get_json(
            "series/observations",
            &[
                ("series_id", series_id),
                ("realtime_start", date),
                ("realtime_end", date),
            ],
        )
        .await?;

    Ok(init!(EconomicSeries {
        series_id: series_id.to_string(),
        title: None,
        units: None,
        frequency: None,
        observations: to_observations(resp)?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_blank_query_or_series_id_is_rejected() {
        let invalid = |result: Result<()>, param: &str| matches!(result, Err(FinanceError::InvalidParameter { param: p, .. }) if p == param);
        assert!(invalid(search(" ", 10).await.map(drop), "query"));
        assert!(invalid(
            series_as_of("", "2024-01-02").await.map(drop),
            "series_id"
        ));
        assert!(invalid(
            crate::adapters::fred::series("  ").await.map(drop),
            "series_id"
        ));
    }

    #[tokio::test]
    async fn search_limit_outside_fred_range_is_rejected() {
        for limit in [0, MAX_SEARCH_RESULTS + 1] {
            assert!(matches!(
                search("gdp", limit).await,
                Err(FinanceError::InvalidParameter { .. })
            ));
        }
    }

    #[test]
    fn maps_a_search_hit_including_fmts_misspelled_envelope_key() {
        let resp: SeriesSearchResponseDTO = serde_json::from_value(serde_json::json!({
            "seriess": [{
                "id": "GDPC1",
                "title": "Real Gross Domestic Product",
                "frequency": "Quarterly",
                "units": "Billions of Chained 2017 Dollars",
                "seasonal_adjustment": "Seasonally Adjusted Annual Rate",
                "observation_start": "1947-01-01",
                "observation_end": "2024-07-01",
                "popularity": 93,
                "notes": "BEA Account Code: A191RX"
            }]
        }))
        .unwrap();

        let out = resp.seriess.into_iter().next().unwrap();
        assert_eq!(out.id, "GDPC1");
        assert_eq!(out.title.as_deref(), Some("Real Gross Domestic Product"));
        assert_eq!(out.frequency.as_deref(), Some("Quarterly"));
        assert_eq!(out.observation_start.unwrap().to_string(), "1947-01-01");
        assert_eq!(out.popularity, Some(93));
    }

    #[test]
    fn missing_envelope_arrays_yield_empty_results() {
        let search: SeriesSearchResponseDTO =
            serde_json::from_value(serde_json::json!({})).unwrap();
        assert!(search.seriess.is_empty());
        let cats: CategoriesResponseDTO = serde_json::from_value(serde_json::json!({})).unwrap();
        assert!(cats.categories.is_empty());
        let rels: ReleasesResponseDTO = serde_json::from_value(serde_json::json!({})).unwrap();
        assert!(rels.releases.is_empty());
    }

    #[test]
    fn maps_categories_and_releases() {
        let cats: CategoriesResponseDTO = serde_json::from_value(serde_json::json!({
            "categories": [{ "id": 32992, "name": "Money, Banking, & Finance", "parent_id": 0 }]
        }))
        .unwrap();
        let cat = cats.categories.into_iter().next().unwrap();
        assert_eq!(cat.id, 32992);
        assert_eq!(cat.parent_id, Some(0));

        let rels: ReleasesResponseDTO = serde_json::from_value(serde_json::json!({
            "releases": [{
                "id": 50,
                "name": "Employment Situation",
                "press_release": true,
                "link": "https://www.bls.gov/news.release/empsit.htm"
            }]
        }))
        .unwrap();
        let rel = rels.releases.into_iter().next().unwrap();
        assert_eq!(rel.name.as_deref(), Some("Employment Situation"));
        assert_eq!(rel.press_release, Some(true));
    }

    /// FRED encodes a missing observation as `"."`; keeping the date with a
    /// `None` value preserves the series' spacing.
    #[test]
    fn missing_observations_keep_their_date() {
        let resp: ObservationsResponseDTO = serde_json::from_value(serde_json::json!({
            "observations": [
                { "date": "2020-01-01", "value": "21538.032" },
                { "date": "2020-04-01", "value": "." },
                { "date": "2020-07-01", "value": "not-a-number" }
            ]
        }))
        .unwrap();

        let obs = to_observations(resp).unwrap();
        assert_eq!(obs.len(), 3);
        assert_eq!(obs[0].value, Some(21538.032));
        assert_eq!(obs[1].date.to_string(), "2020-04-01");
        assert_eq!(obs[1].value, None);
        assert_eq!(obs[2].value, None);
    }
}

//! Wire shapes of the EFTS search response.

use finance_query_base::init;
use finance_query_base::models::filings::{FilingSearchHit, FilingSearchResults};
use finance_query_base::support::common::dates::parse_date;
use serde::Deserialize;

/// Top-level `search-index` response.
#[derive(Debug, Deserialize)]
pub(super) struct EdgarSearchResultsDTO {
    #[serde(default)]
    hits: Option<EdgarSearchHitsContainerDTO>,
}

impl From<EdgarSearchResultsDTO> for FilingSearchResults {
    fn from(d: EdgarSearchResultsDTO) -> Self {
        let (total, hits) = d
            .hits
            .map(|h| (h.total.and_then(|t| t.value), h.hits))
            .unwrap_or_default();
        init!(FilingSearchResults {
            hits: hits.into_iter().map(Into::into).collect(),
            total,
        })
    }
}

#[derive(Debug, Deserialize)]
struct EdgarSearchHitsContainerDTO {
    #[serde(default)]
    total: Option<EdgarSearchTotalDTO>,
    #[serde(default)]
    hits: Vec<EdgarSearchHitDTO>,
}

#[derive(Debug, Deserialize)]
struct EdgarSearchTotalDTO {
    #[serde(default)]
    value: Option<u64>,
}

/// One Elasticsearch hit.
#[derive(Debug, Deserialize)]
struct EdgarSearchHitDTO {
    /// Hit id, `"{accession}:{document}"`.
    #[serde(default, rename = "_id")]
    id: Option<String>,
    #[serde(default, rename = "_score")]
    score: Option<f64>,
    #[serde(default, rename = "_source")]
    source: Option<EdgarSearchSourceDTO>,
}

#[derive(Debug, Default, Deserialize)]
struct EdgarSearchSourceDTO {
    #[serde(default)]
    file_date: Option<String>,
    #[serde(default)]
    form: Option<String>,
    #[serde(default)]
    adsh: Option<String>,
    #[serde(default)]
    period_ending: Option<String>,
    #[serde(default)]
    ciks: Vec<String>,
    #[serde(default)]
    display_names: Vec<String>,
}

impl From<EdgarSearchHitDTO> for FilingSearchHit {
    fn from(d: EdgarSearchHitDTO) -> Self {
        let source = d.source.unwrap_or_default();
        init!(FilingSearchHit {
            accession_number: source.adsh,
            form: source.form,
            filed_date: source.file_date.as_deref().and_then(parse_date),
            period_ending: source.period_ending.as_deref().and_then(parse_date),
            score: d.score,
            url: hit_url(d.id.as_deref(), &source.ciks),
            company_names: source.display_names,
            ciks: source.ciks,
        })
    }
}

/// EFTS hit ids are `"{accession}:{document}"`; the document half is what makes
/// a direct archive URL possible, so a hit without it gets no URL rather than a
/// guessed one.
fn hit_url(id: Option<&str>, ciks: &[String]) -> Option<String> {
    let (accession, document) = id?.split_once(':')?;
    if document.is_empty() {
        return None;
    }
    let cik = ciks.first()?.trim_start_matches('0');
    if cik.is_empty() {
        return None;
    }
    Some(format!(
        "https://www.sec.gov/Archives/edgar/data/{}/{}/{}",
        cik,
        accession.replace('-', ""),
        document
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn parse(json: serde_json::Value) -> FilingSearchResults {
        serde_json::from_value::<EdgarSearchResultsDTO>(json)
            .unwrap()
            .into()
    }

    fn results_json() -> serde_json::Value {
        serde_json::json!({
            "hits": {
                "total": { "value": 2, "relation": "eq" },
                "max_score": 1.5,
                "hits": [
                    {
                        "_index": "edgar-filings",
                        "_id": "0000320193-24-000123:aapl-20240928.htm",
                        "_score": 1.5,
                        "_source": {
                            "ciks": ["0000320193"],
                            "file_date": "2024-11-01",
                            "form": "10-K",
                            "adsh": "0000320193-24-000123",
                            "display_names": ["Apple Inc. (AAPL)"],
                            "period_ending": "2024-09-28",
                            "root_forms": ["10-K"],
                            "sics": ["3571"]
                        }
                    },
                    {
                        "_id": "0000789019-24-000090",
                        "_score": 1.1,
                        "_source": {
                            "ciks": ["0000789019"],
                            "form": "8-K",
                            "adsh": "0000789019-24-000090",
                            "display_names": ["MICROSOFT CORP (MSFT)"]
                        }
                    }
                ]
            }
        })
    }

    #[test]
    fn flattens_efts_hits_into_canonical_shape() {
        let results = parse(results_json());
        let hits = &results.hits;

        assert_eq!(results.total, Some(2));
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].form.as_deref(), Some("10-K"));
        assert_eq!(
            hits[0].accession_number.as_deref(),
            Some("0000320193-24-000123")
        );
        assert_eq!(hits[0].filed_date, NaiveDate::from_ymd_opt(2024, 11, 1));
        assert_eq!(hits[0].period_ending, NaiveDate::from_ymd_opt(2024, 9, 28));
        assert_eq!(hits[0].company_names, vec!["Apple Inc. (AAPL)"]);
        assert_eq!(hits[0].score, Some(1.5));
    }

    #[test]
    fn derives_the_archive_url_from_the_hit_id() {
        let hits = parse(results_json()).hits;

        assert_eq!(
            hits[0].url.as_deref(),
            Some(
                "https://www.sec.gov/Archives/edgar/data/320193/000032019324000123/aapl-20240928.htm"
            )
        );
        assert_eq!(hits[1].url, None);
    }

    #[test]
    fn hit_url_declines_incomplete_inputs() {
        let ciks = vec!["0000320193".to_string()];
        assert_eq!(hit_url(None, &ciks), None);
        assert_eq!(hit_url(Some("0000320193-24-000123:"), &ciks), None);
        assert_eq!(hit_url(Some("a:b.htm"), &[]), None);
        assert_eq!(hit_url(Some("a:b.htm"), &["0000".to_string()]), None);
    }

    #[test]
    fn empty_results_yield_no_hits() {
        let results = parse(serde_json::json!({}));
        assert!(results.hits.is_empty());
        assert_eq!(results.total, None);
    }
}

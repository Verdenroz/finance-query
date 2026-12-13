//! Wire shapes of the EFTS search response.

use finance_query_base::init;
use finance_query_base::models::filings::{
    EdgarSearchHit, EdgarSearchHitsContainer, EdgarSearchResults, EdgarSearchSource,
    EdgarSearchTotal,
};
use finance_query_base::support::common::dates::parse_date;
use serde::Deserialize;

/// Top-level `search-index` response.
#[derive(Debug, Deserialize)]
pub(super) struct EdgarSearchResultsDTO {
    /// Echoed Elasticsearch query DSL.
    #[serde(default)]
    query: Option<serde_json::Value>,
    /// Nested hits container.
    #[serde(default)]
    hits: Option<EdgarSearchHitsContainerDTO>,
}

impl From<EdgarSearchResultsDTO> for EdgarSearchResults {
    fn from(d: EdgarSearchResultsDTO) -> Self {
        init!(EdgarSearchResults {
            query: d.query,
            hits: d.hits.map(Into::into),
        })
    }
}

/// Hits plus Elasticsearch metadata.
#[derive(Debug, Deserialize)]
struct EdgarSearchHitsContainerDTO {
    /// Total matching documents.
    #[serde(default)]
    total: Option<EdgarSearchTotal>,
    /// Maximum relevance score.
    #[serde(default)]
    max_score: Option<f64>,
    /// Hits on this page.
    #[serde(default)]
    hits: Vec<EdgarSearchHitDTO>,
}

impl From<EdgarSearchHitsContainerDTO> for EdgarSearchHitsContainer {
    fn from(d: EdgarSearchHitsContainerDTO) -> Self {
        init!(EdgarSearchHitsContainer {
            total: d.total,
            max_score: d.max_score,
            hits: d.hits.into_iter().map(Into::into).collect(),
        })
    }
}

/// One Elasticsearch hit.
#[derive(Debug, Deserialize)]
struct EdgarSearchHitDTO {
    /// Index name.
    #[serde(default, rename = "_index")]
    index: Option<String>,
    /// Hit id, `"{accession}:{document}"`.
    #[serde(default, rename = "_id")]
    id: Option<String>,
    /// Relevance score.
    #[serde(default, rename = "_score")]
    score: Option<f64>,
    /// The filing data.
    #[serde(default, rename = "_source")]
    source: Option<EdgarSearchSourceDTO>,
}

impl From<EdgarSearchHitDTO> for EdgarSearchHit {
    fn from(d: EdgarSearchHitDTO) -> Self {
        init!(EdgarSearchHit {
            _index: d.index,
            _id: d.id,
            _score: d.score,
            _source: d.source.map(Into::into),
        })
    }
}

/// The filing data inside a hit.
#[derive(Debug, Deserialize)]
struct EdgarSearchSourceDTO {
    /// Filing date.
    #[serde(default)]
    file_date: Option<String>,
    /// Form type.
    #[serde(default)]
    form: Option<String>,
    /// Accession number.
    #[serde(default)]
    adsh: Option<String>,
    /// Period ending date.
    #[serde(default)]
    period_ending: Option<String>,
    /// CIK numbers.
    #[serde(default)]
    ciks: Vec<String>,
    /// Company names with tickers.
    #[serde(default)]
    display_names: Vec<String>,
    /// Root form types.
    #[serde(default)]
    root_forms: Vec<String>,
    /// SIC codes.
    #[serde(default)]
    sics: Vec<String>,
}

impl From<EdgarSearchSourceDTO> for EdgarSearchSource {
    fn from(d: EdgarSearchSourceDTO) -> Self {
        init!(EdgarSearchSource {
            file_date: d.file_date.as_deref().and_then(parse_date),
            form: d.form,
            adsh: d.adsh,
            period_ending: d.period_ending.as_deref().and_then(parse_date),
            ciks: d.ciks,
            display_names: d.display_names,
            root_forms: d.root_forms,
            sics: d.sics,
        })
    }
}

//! Provider-neutral full-text filing search models.
//!
//! Served through the [`Capability::FILINGS`](finance_query_types::Capability::FILINGS)
//! route and by `edgar::search`; EDGAR is currently the only provider.

use chrono::NaiveDate;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// Which parts of a full-text search to constrain.
#[derive(Debug, Clone, Default, Init)]
#[non_exhaustive]
pub struct FilingSearchFilters {
    /// Restrict to these form types (e.g. `["10-K", "8-K"]`).
    pub forms: Option<Vec<String>>,
    /// Earliest filing date.
    pub start_date: Option<NaiveDate>,
    /// Latest filing date.
    pub end_date: Option<NaiveDate>,
    /// Restrict to a single filer's CIK.
    pub cik: Option<u64>,
    /// Maximum hits to return, from 1 to 10,000. EDGAR returns 100 when unset.
    pub limit: Option<u32>,
    /// Hits to skip, for paging. EDGAR serves only the first 10,000 hits.
    pub offset: Option<u32>,
}

impl FilingSearchFilters {
    /// Restrict the search to these form types.
    pub fn forms<S: Into<String>, I: IntoIterator<Item = S>>(mut self, forms: I) -> Self {
        self.forms = Some(forms.into_iter().map(Into::into).collect());
        self
    }

    /// Restrict the search to filings on or after `date`.
    pub fn from(mut self, date: NaiveDate) -> Self {
        self.start_date = Some(date);
        self
    }

    /// Restrict the search to filings on or before `date`.
    pub fn to(mut self, date: NaiveDate) -> Self {
        self.end_date = Some(date);
        self
    }

    /// Restrict the search to one filer.
    pub fn cik(mut self, cik: u64) -> Self {
        self.cik = Some(cik);
        self
    }

    /// Cap the number of hits returned.
    pub fn limit(mut self, limit: u32) -> Self {
        self.limit = Some(limit);
        self
    }

    /// Skip this many hits, for paging.
    pub fn offset(mut self, offset: u32) -> Self {
        self.offset = Some(offset);
        self
    }
}

/// One filing matching a full-text search.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct FilingSearchHit {
    /// Accession number of the filing.
    pub accession_number: Option<String>,
    /// Form type (e.g. `"10-K"`).
    pub form: Option<String>,
    /// Filing date (`YYYY-MM-DD`).
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(default, deserialize_with = "crate::kit::common::dates::lenient_date")]
    pub filed_date: Option<NaiveDate>,
    /// Period the filing covers (`YYYY-MM-DD`).
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(default, deserialize_with = "crate::kit::common::dates::lenient_date")]
    pub period_ending: Option<NaiveDate>,
    /// Relevance score assigned by the provider's search index.
    pub score: Option<f64>,
    /// Direct URL to the matching document, when it can be derived.
    pub url: Option<String>,
    /// Filer display names, as the provider spells them.
    #[cfg_attr(feature = "dataframe", dataframe(list))]
    pub company_names: Vec<String>,
    /// Filer CIKs.
    #[cfg_attr(feature = "dataframe", dataframe(list))]
    pub ciks: Vec<String>,
}

/// One page of full-text search results.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct FilingSearchResults {
    /// Matching filings, most relevant first.
    pub hits: Vec<FilingSearchHit>,
    /// Matches across every page. EDGAR stops counting at 10,000, so a larger
    /// result set reports 10,000.
    pub total: Option<u64>,
}

#[cfg(feature = "dataframe")]
impl FilingSearchResults {
    /// Convert the hits to a polars DataFrame, one row per hit.
    ///
    /// # Example
    ///
    /// ```no_run
    /// # #[cfg(feature = "dataframe")]
    /// # use finance_query::{FilingSearchFilters, edgar};
    /// # #[cfg(feature = "dataframe")]
    /// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// # edgar::init("user@example.com")?;
    /// let results = edgar::search("revenue", &FilingSearchFilters::default().forms(["10-K"])).await?;
    /// let df = results.to_dataframe()?;
    /// println!("{df:?}");
    /// # Ok(())
    /// # }
    /// ```
    pub fn to_dataframe(&self) -> ::polars::prelude::PolarsResult<::polars::prelude::DataFrame> {
        FilingSearchHit::vec_to_dataframe(&self.hits)
    }
}

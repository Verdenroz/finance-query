//! Wire shape of the submissions response.

use chrono::NaiveDate;
use finance_query_base::init;
use finance_query_base::models::filings::{
    EdgarFiling, EdgarFilingFile, EdgarFilings, EdgarSubmissions,
};
use finance_query_base::support::common::dates::parse_instant;
use serde::Deserialize;

/// Top-level `submissions/CIK{padded}.json` response.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EdgarSubmissionsDTO {
    #[serde(default)]
    cik: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    entity_type: Option<String>,
    #[serde(default)]
    sic: Option<String>,
    #[serde(default)]
    sic_description: Option<String>,
    #[serde(default)]
    tickers: Vec<String>,
    #[serde(default)]
    exchanges: Vec<String>,
    #[serde(default)]
    state_of_incorporation: Option<String>,
    #[serde(default)]
    fiscal_year_end: Option<String>,
    #[serde(default)]
    ein: Option<String>,
    #[serde(default)]
    website: Option<String>,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    insider_transaction_for_owner_exists: Option<u8>,
    #[serde(default)]
    insider_transaction_for_issuer_exists: Option<u8>,
    #[serde(default)]
    filings: Option<EdgarFilingsDTO>,
}

impl From<EdgarSubmissionsDTO> for EdgarSubmissions {
    fn from(d: EdgarSubmissionsDTO) -> Self {
        init!(EdgarSubmissions {
            cik: d.cik.and_then(|cik| cik.parse().ok()),
            name: non_empty(d.name),
            entity_type: non_empty(d.entity_type),
            sic: non_empty(d.sic),
            sic_description: non_empty(d.sic_description),
            tickers: d.tickers,
            exchanges: d.exchanges,
            state_of_incorporation: non_empty(d.state_of_incorporation),
            fiscal_year_end: non_empty(d.fiscal_year_end),
            ein: non_empty(d.ein),
            website: non_empty(d.website),
            category: non_empty(d.category),
            insider_transaction_for_owner_exists: d
                .insider_transaction_for_owner_exists
                .map(|v| v != 0),
            insider_transaction_for_issuer_exists: d
                .insider_transaction_for_issuer_exists
                .map(|v| v != 0),
            filings: d.filings.map(Into::into),
        })
    }
}

#[derive(Debug, Deserialize)]
struct EdgarFilingsDTO {
    #[serde(default)]
    recent: Option<EdgarFilingColumnsDTO>,
    #[serde(default)]
    files: Vec<EdgarFilingFile>,
}

impl From<EdgarFilingsDTO> for EdgarFilings {
    fn from(d: EdgarFilingsDTO) -> Self {
        init!(EdgarFilings {
            recent: d
                .recent
                .map(EdgarFilingColumnsDTO::into_rows)
                .unwrap_or_default(),
            files: d.files,
        })
    }
}

/// Recent filings as SEC sends them: one array per column, index-aligned.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EdgarFilingColumnsDTO {
    #[serde(default)]
    accession_number: Vec<String>,
    #[serde(
        default,
        deserialize_with = "finance_query_base::support::common::dates::lenient_date_vec"
    )]
    filing_date: Vec<Option<NaiveDate>>,
    #[serde(
        default,
        deserialize_with = "finance_query_base::support::common::dates::lenient_date_vec"
    )]
    report_date: Vec<Option<NaiveDate>>,
    #[serde(default)]
    acceptance_date_time: Vec<String>,
    #[serde(default)]
    form: Vec<String>,
    #[serde(default)]
    size: Vec<u64>,
    #[serde(default, rename = "isXBRL")]
    is_xbrl: Vec<u8>,
    #[serde(default, rename = "isInlineXBRL")]
    is_inline_xbrl: Vec<u8>,
    #[serde(default)]
    primary_document: Vec<String>,
    #[serde(default)]
    primary_doc_description: Vec<String>,
}

impl EdgarFilingColumnsDTO {
    /// One filing per index; rows past the end of `accessionNumber` or `form` are dropped.
    fn into_rows(self) -> Vec<EdgarFiling> {
        let mut filing_date = self.filing_date.into_iter();
        let mut report_date = self.report_date.into_iter();
        let mut accepted = self.acceptance_date_time.into_iter();
        let mut size = self.size.into_iter();
        let mut is_xbrl = self.is_xbrl.into_iter();
        let mut is_inline_xbrl = self.is_inline_xbrl.into_iter();
        let mut document = self.primary_document.into_iter();
        let mut description = self.primary_doc_description.into_iter();
        self.accession_number
            .into_iter()
            .zip(self.form)
            .map(|(accession_number, form)| {
                init!(EdgarFiling {
                    accession_number,
                    filing_date: filing_date.next().flatten(),
                    report_date: report_date.next().flatten(),
                    acceptance_date_time: accepted.next().as_deref().and_then(parse_instant),
                    form,
                    size: size.next(),
                    is_xbrl: is_xbrl.next().is_some_and(|v| v != 0),
                    is_inline_xbrl: is_inline_xbrl.next().is_some_and(|v| v != 0),
                    primary_document: non_empty(document.next()),
                    primary_doc_description: non_empty(description.next()),
                })
            })
            .collect()
    }
}

fn non_empty(value: Option<String>) -> Option<String> {
    value.filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> EdgarSubmissions {
        let body = include_str!("../../../../../tests/fixtures/edgar/submissions_recent.json");
        serde_json::from_str::<EdgarSubmissionsDTO>(body)
            .unwrap()
            .into()
    }

    #[test]
    fn rows_stay_aligned_when_a_middle_description_is_empty() {
        let recent = fixture().filings.unwrap().recent;
        assert_eq!(recent.len(), 3);
        assert_eq!(recent[1].form, "4");
        assert_eq!(recent[1].primary_doc_description, None);
        assert_eq!(recent[1].report_date, None);
        assert_eq!(recent[2].form, "10-Q");
        assert_eq!(recent[2].primary_doc_description.as_deref(), Some("10-Q"));
        assert_eq!(
            recent[2].primary_document.as_deref(),
            Some("aapl-20240629.htm")
        );
        assert_eq!(recent[2].report_date, NaiveDate::from_ymd_opt(2024, 6, 29));
        assert_eq!(recent[2].acceptance_date_time, Some(1_722_615_300));
        assert!(recent[2].is_xbrl);
        assert!(!recent[1].is_inline_xbrl);
    }

    #[test]
    fn metadata_flags_and_blank_strings_are_typed() {
        let submissions = fixture();
        assert_eq!(submissions.website, None);
        assert_eq!(
            submissions.insider_transaction_for_owner_exists,
            Some(false)
        );
        assert_eq!(
            submissions.insider_transaction_for_issuer_exists,
            Some(true)
        );
        let files = submissions.filings.unwrap().files;
        assert_eq!(files[0].filing_from, NaiveDate::from_ymd_opt(1994, 1, 26));
        assert_eq!(files[0].filing_to, NaiveDate::from_ymd_opt(2015, 5, 11));
    }

    #[test]
    fn missing_and_unparseable_columns_are_none() {
        let dto: EdgarFilingColumnsDTO = serde_json::from_value(serde_json::json!({
            "accessionNumber": ["1"],
            "acceptanceDateTime": [""],
            "form": ["4"]
        }))
        .unwrap();
        let rows = dto.into_rows();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].acceptance_date_time, None);
        assert_eq!(rows[0].size, None);
        assert!(!rows[0].is_xbrl);
    }
}

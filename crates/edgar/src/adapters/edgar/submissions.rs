//! Wire shape of the submissions response.

use chrono::NaiveDate;
use finance_query_base::init;
use finance_query_base::models::filings::{
    EdgarFiling, EdgarFilingFile, EdgarFilings, EdgarSubmissions,
};
use finance_query_base::support::common::dates;
use serde::Deserialize;
use serde::de::{DeserializeSeed, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use std::fmt;
use std::num::NonZeroU64;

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
    exchanges: Vec<Option<String>>,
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
        let cik = d.cik.and_then(|cik| cik.parse().ok());
        let mut filings: Option<EdgarFilings> = d.filings.map(Into::into);
        if let Some(filings) = &mut filings {
            for filing in &mut filings.recent {
                filing.cik = cik.and_then(NonZeroU64::new);
            }
        }
        init!(EdgarSubmissions {
            cik,
            name: non_empty(d.name),
            entity_type: non_empty(d.entity_type),
            sic: non_empty(d.sic),
            sic_description: non_empty(d.sic_description),
            tickers: d.tickers,
            exchanges: d
                .exchanges
                .into_iter()
                .map(Option::unwrap_or_default)
                .collect(),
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
            filings,
        })
    }
}

#[derive(Debug, Deserialize)]
struct EdgarFilingsDTO {
    #[serde(default)]
    recent: Option<RecentFilings>,
    #[serde(default)]
    files: Vec<EdgarFilingFile>,
}

impl From<EdgarFilingsDTO> for EdgarFilings {
    fn from(d: EdgarFilingsDTO) -> Self {
        init!(EdgarFilings {
            recent: d.recent.map(|r| r.0).unwrap_or_default(),
            files: d.files,
        })
    }
}

/// Recent filings, read from SEC's index-aligned column arrays straight into rows.
///
/// Rows past the end of `accessionNumber` or `form` are dropped.
#[derive(Debug)]
struct RecentFilings(Vec<EdgarFiling>);

/// An older submissions page, which holds the same columns at its top level.
#[derive(Debug, Deserialize)]
#[serde(transparent)]
pub(super) struct EdgarFilingsPageDTO(RecentFilings);

impl EdgarFilingsPageDTO {
    pub(super) fn into_filings(self, cik: u64) -> Vec<EdgarFiling> {
        let mut filings = self.0.0;
        for filing in &mut filings {
            filing.cik = NonZeroU64::new(cik);
        }
        filings
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Column {
    AccessionNumber,
    FilingDate,
    ReportDate,
    AcceptanceDateTime,
    Form,
    Size,
    #[serde(rename = "isXBRL")]
    IsXbrl,
    #[serde(rename = "isInlineXBRL")]
    IsInlineXbrl,
    PrimaryDocument,
    PrimaryDocDescription,
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
struct LenientDate(#[serde(deserialize_with = "dates::lenient_date")] Option<NaiveDate>);

#[derive(Deserialize)]
struct LenientInstant(#[serde(deserialize_with = "dates::lenient_instant")] Option<i64>);

impl<'de> Deserialize<'de> for RecentFilings {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(RecentVisitor)
    }
}

struct RecentVisitor;

impl<'de> Visitor<'de> for RecentVisitor {
    type Value = RecentFilings;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("SEC recent filings columns")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut rows = Vec::new();
        let (mut accessions, mut forms) = (0, 0);
        while let Some(column) = map.next_key::<Column>()? {
            if let Column::Other = column {
                map.next_value::<IgnoredAny>()?;
                continue;
            }
            let filled = map.next_value_seed(ColumnSeed {
                rows: &mut rows,
                column,
            })?;
            match column {
                Column::AccessionNumber => accessions = filled,
                Column::Form => forms = filled,
                _ => {}
            }
        }
        rows.truncate(accessions.min(forms));
        Ok(RecentFilings(rows))
    }
}

struct ColumnSeed<'a> {
    rows: &'a mut Vec<EdgarFiling>,
    column: Column,
}

impl<'de> DeserializeSeed<'de> for ColumnSeed<'_> {
    type Value = usize;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<usize, D::Error> {
        deserializer.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for ColumnSeed<'_> {
    type Value = usize;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a column array")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<usize, A::Error> {
        let rows = self.rows;
        match self.column {
            Column::AccessionNumber => fill(&mut seq, rows, |r, v| r.accession_number = v),
            Column::FilingDate => fill(&mut seq, rows, |r, LenientDate(v)| r.filing_date = v),
            Column::ReportDate => fill(&mut seq, rows, |r, LenientDate(v)| r.report_date = v),
            Column::AcceptanceDateTime => fill(&mut seq, rows, |r, LenientInstant(v)| {
                r.acceptance_date_time = v;
            }),
            Column::Form => fill(&mut seq, rows, |r, v| r.form = v),
            Column::Size => fill(&mut seq, rows, |r, v| r.size = Some(v)),
            Column::IsXbrl => fill(&mut seq, rows, |r, v: u8| r.is_xbrl = v != 0),
            Column::IsInlineXbrl => fill(&mut seq, rows, |r, v: u8| r.is_inline_xbrl = v != 0),
            Column::PrimaryDocument => fill(&mut seq, rows, |r, v| {
                r.primary_document = non_empty(Some(v));
            }),
            Column::PrimaryDocDescription => fill(&mut seq, rows, |r, v| {
                r.primary_doc_description = non_empty(Some(v));
            }),
            Column::Other => Ok(0),
        }
    }
}

/// Write each element of `seq` into the row at its index, adding blank rows as needed.
fn fill<'de, A, T, F>(seq: &mut A, rows: &mut Vec<EdgarFiling>, set: F) -> Result<usize, A::Error>
where
    A: SeqAccess<'de>,
    T: Deserialize<'de>,
    F: Fn(&mut EdgarFiling, T),
{
    let mut index = 0;
    while let Some(value) = seq.next_element::<T>()? {
        if index == rows.len() {
            rows.push(blank_filing());
        }
        set(&mut rows[index], value);
        index += 1;
    }
    Ok(index)
}

fn blank_filing() -> EdgarFiling {
    init!(EdgarFiling {
        accession_number: String::new(),
        filing_date: None,
        report_date: None,
        acceptance_date_time: None,
        form: String::new(),
        size: None,
        is_xbrl: false,
        is_inline_xbrl: false,
        primary_document: None,
        primary_doc_description: None,
        cik: None,
        company_name: None,
    })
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
    fn a_ticker_with_no_listed_exchange_keeps_its_slot() {
        let body = r#"{"cik":"2156068","tickers":["INBT","INBTW"],"exchanges":[null,"Nasdaq"]}"#;
        let subs: EdgarSubmissions = serde_json::from_str::<EdgarSubmissionsDTO>(body)
            .unwrap()
            .into();
        assert_eq!(subs.tickers, ["INBT", "INBTW"]);
        assert_eq!(subs.exchanges, ["", "Nasdaq"]);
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
    fn a_filing_made_by_an_agent_links_under_the_company() {
        let recent = fixture().filings.unwrap().recent;
        assert_eq!(recent[1].accession_number, "0001140361-24-045678");
        assert!(
            recent
                .iter()
                .all(|f| f.cik.map(NonZeroU64::get) == Some(320193))
        );
        assert!(
            recent[1]
                .edgar_url()
                .contains("/edgar/data/320193/000114036124045678/"),
            "{}",
            recent[1].edgar_url()
        );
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
        let RecentFilings(rows) = serde_json::from_value(serde_json::json!({
            "accessionNumber": ["1", "2"],
            "acceptanceDateTime": ["", "2024-01-01T00:00:00.000Z", "2024-01-02T00:00:00.000Z"],
            "form": ["4"]
        }))
        .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].acceptance_date_time, None);
        assert_eq!(rows[0].size, None);
        assert!(!rows[0].is_xbrl);
    }
}

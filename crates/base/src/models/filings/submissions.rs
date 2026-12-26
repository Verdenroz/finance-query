//! EDGAR Submissions API models.
//!
//! Models for the filing history and company metadata from
//! `https://data.sec.gov/submissions/CIK{padded}.json`.

use std::num::NonZeroU64;

use chrono::NaiveDate;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// Full submissions response for a company from SEC EDGAR.
///
/// Contains company metadata and filing history. The `filings` field holds
/// the most recent ~1000 filings inline, with links to older history files.
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct EdgarSubmissions {
    /// SEC Central Index Key
    #[serde(default)]
    pub cik: Option<u64>,

    /// Company name
    #[serde(default)]
    pub name: Option<String>,

    /// Entity type (e.g., "operating")
    #[serde(default)]
    pub entity_type: Option<String>,

    /// Standard Industrial Classification code
    #[serde(default)]
    pub sic: Option<String>,

    /// SIC description
    #[serde(default)]
    pub sic_description: Option<String>,

    /// Ticker symbols associated with this entity
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(list))]
    pub tickers: Vec<String>,

    /// Stock exchange of each entry in `tickers`, empty where SEC lists none
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(list))]
    pub exchanges: Vec<String>,

    /// State of incorporation
    #[serde(default)]
    pub state_of_incorporation: Option<String>,

    /// Fiscal year end (MMDD format, e.g., "0930" for September 30)
    #[serde(default)]
    pub fiscal_year_end: Option<String>,

    /// Employer Identification Number
    #[serde(default)]
    pub ein: Option<String>,

    /// Company website (often empty in SEC data)
    #[serde(default)]
    pub website: Option<String>,

    /// Filer category (e.g., "Large accelerated filer")
    #[serde(default)]
    pub category: Option<String>,

    /// Whether insider transaction data exists for this entity as owner
    #[serde(default)]
    pub insider_transaction_for_owner_exists: Option<bool>,

    /// Whether insider transaction data exists for this entity as issuer
    #[serde(default)]
    pub insider_transaction_for_issuer_exists: Option<bool>,

    /// Filing history
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(nested))]
    pub filings: Option<EdgarFilings>,
}

/// Container for recent filings and links to older filing history files.
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct EdgarFilings {
    /// Recent filings (up to ~1000, inline in the response), newest first
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(nested))]
    pub recent: Vec<EdgarFiling>,

    /// Links to additional filing history JSON files
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(nested))]
    pub files: Vec<EdgarFilingFile>,
}

/// Reference to an additional filing history file for older filings.
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct EdgarFilingFile {
    /// Filename of the additional filings JSON (relative to submissions URL)
    #[serde(default)]
    pub name: Option<String>,

    /// Number of filings in this file
    #[serde(default)]
    pub filing_count: Option<u32>,

    /// Earliest filing date in this file
    #[cfg_attr(
        feature = "dataframe",
        dataframe(date, time_exempt = "SEC field name for the earliest filing date")
    )]
    #[serde(default, deserialize_with = "crate::kit::common::dates::lenient_date")]
    pub filing_from: Option<NaiveDate>,

    /// Latest filing date in this file
    #[cfg_attr(
        feature = "dataframe",
        dataframe(date, time_exempt = "SEC field name for the latest filing date")
    )]
    #[serde(default, deserialize_with = "crate::kit::common::dates::lenient_date")]
    pub filing_to: Option<NaiveDate>,
}

/// A single SEC filing with metadata.
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[non_exhaustive]
pub struct EdgarFiling {
    /// Accession number (unique filing identifier, e.g., "0000320193-24-000123")
    pub accession_number: String,
    /// Filing date
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(default)]
    pub filing_date: Option<NaiveDate>,
    /// Report date, `None` for form types that have none
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(default)]
    pub report_date: Option<NaiveDate>,
    /// When EDGAR accepted the filing, Unix epoch seconds (UTC)
    #[cfg_attr(feature = "dataframe", dataframe(datetime = "s"))]
    #[serde(default)]
    pub acceptance_date_time: Option<i64>,
    /// Form type (e.g., "10-K", "10-Q", "8-K")
    pub form: String,
    /// Filing size in bytes
    #[serde(default)]
    pub size: Option<u64>,
    /// Whether the filing contains XBRL data
    pub is_xbrl: bool,
    /// Whether the filing contains Inline XBRL data
    pub is_inline_xbrl: bool,
    /// Primary document filename
    #[serde(default)]
    pub primary_document: Option<String>,
    /// Primary document description
    #[serde(default)]
    pub primary_doc_description: Option<String>,
    /// CIK of the company whose submissions list this filing came from.
    ///
    /// [`edgar_url`](Self::edgar_url) links under this CIK. The accession
    /// number's prefix is the filer's CIK, which for a filing made through a
    /// filing agent is the agent's, not the company's.
    ///
    /// A CIK is never zero, so this costs no space beyond the CIK itself.
    #[serde(default)]
    pub cik: Option<NonZeroU64>,
    /// Name of the company under [`cik`](Self::cik).
    ///
    /// `None` on the rows of [`EdgarFilings::recent`], where
    /// [`EdgarSubmissions::name`] holds it once for all of them.
    #[serde(default)]
    pub company_name: Option<String>,
}

impl EdgarFiling {
    /// Get the URL to view this filing on SEC EDGAR.
    ///
    /// Links the primary document, or the filing's full text when SEC names no
    /// primary document, as for many filings from the 1990s.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use finance_query::edgar;
    ///
    /// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// edgar::init("user@example.com")?;
    /// let cik = edgar::resolve_cik("AAPL").await?;
    /// let submissions = edgar::submissions(cik).await?;
    ///
    /// if let Some(filings) = &submissions.filings {
    ///     for filing in &filings.recent {
    ///         println!("Filing URL: {}", filing.edgar_url());
    ///     }
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn edgar_url(&self) -> String {
        // Accession number format: FILER-YY-SEQUENCE (e.g., "0000320193-24-000123").
        // The filer prefix is only the company's CIK when the company filed itself.
        let cik = match self.cik {
            Some(cik) => cik.get().to_string(),
            None => self
                .accession_number
                .split('-')
                .next()
                .unwrap_or("")
                .trim_start_matches('0')
                .to_string(),
        };
        let accession_no_dashes = self.accession_number.replace('-', "");

        match &self.primary_document {
            None => format!(
                "https://www.sec.gov/Archives/edgar/data/{}/{}.txt",
                cik, self.accession_number
            ),
            Some(document) => format!(
                "https://www.sec.gov/Archives/edgar/data/{}/{}/{}",
                cik, accession_no_dashes, document
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ten_k() -> EdgarFiling {
        EdgarFiling {
            accession_number: "0000320193-25-000079".to_string(),
            filing_date: NaiveDate::from_ymd_opt(2025, 10, 30),
            report_date: NaiveDate::from_ymd_opt(2025, 9, 27),
            acceptance_date_time: Some(1_761_856_200),
            form: "10-K".to_string(),
            size: Some(15000000),
            is_xbrl: true,
            is_inline_xbrl: true,
            primary_document: Some("aapl-20250927.htm".to_string()),
            primary_doc_description: Some("10-K".to_string()),
            cik: NonZeroU64::new(320193),
            company_name: None,
        }
    }

    #[test]
    #[cfg(feature = "dataframe")]
    fn test_edgar_filing_dataframe_conversion() {
        let df = EdgarFiling::vec_to_dataframe(&[ten_k()]).unwrap();
        assert_eq!(df.height(), 1);
        let dtype = |name: &str| df.column(name).unwrap().dtype().to_string();
        assert_eq!(dtype("accession_number"), "str");
        assert_eq!(dtype("filing_date"), "date");
        assert_eq!(dtype("report_date"), "date");
        assert_eq!(dtype("acceptance_date_time"), "datetime[μs, UTC]");
        assert_eq!(dtype("is_xbrl"), "bool");
        let accepted = df
            .column("acceptance_date_time")
            .unwrap()
            .datetime()
            .unwrap();
        assert_eq!(accepted.phys.get(0), Some(1_761_856_200_000_000));
    }

    #[test]
    fn submissions_round_trip_through_their_own_json() {
        let submissions = EdgarSubmissions {
            cik: Some(320193),
            name: Some("Apple Inc.".to_string()),
            entity_type: None,
            sic: None,
            sic_description: None,
            tickers: vec!["AAPL".to_string()],
            exchanges: vec![],
            state_of_incorporation: None,
            fiscal_year_end: None,
            ein: None,
            website: None,
            category: None,
            insider_transaction_for_owner_exists: Some(false),
            insider_transaction_for_issuer_exists: Some(true),
            filings: Some(EdgarFilings {
                recent: vec![ten_k()],
                files: vec![EdgarFilingFile {
                    name: Some("CIK0000320193-submissions-001.json".to_string()),
                    filing_count: Some(1234),
                    filing_from: NaiveDate::from_ymd_opt(1994, 1, 26),
                    filing_to: NaiveDate::from_ymd_opt(2015, 5, 11),
                }],
            }),
        };

        let json = serde_json::to_value(&submissions).unwrap();
        let filing = &json["filings"]["recent"][0];
        assert_eq!(filing["isXbrl"], true);
        assert_eq!(filing["isInlineXbrl"], true);
        assert_eq!(filing["acceptanceDateTime"], 1_761_856_200);
        assert_eq!(filing["filingDate"], "2025-10-30");
        assert_eq!(json["filings"]["files"][0]["filingFrom"], "1994-01-26");
        assert_eq!(json["insiderTransactionForIssuerExists"], true);

        let back: EdgarSubmissions = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(serde_json::to_value(&back).unwrap(), json);
    }

    #[test]
    fn test_edgar_filing_url() {
        assert_eq!(
            ten_k().edgar_url(),
            "https://www.sec.gov/Archives/edgar/data/320193/000032019325000079/aapl-20250927.htm"
        );
    }

    #[test]
    fn edgar_url_of_an_agent_filed_filing_links_under_the_company() {
        let filing = EdgarFiling {
            accession_number: "0000950170-24-087843".to_string(),
            primary_document: Some("msft-20240630.htm".to_string()),
            cik: NonZeroU64::new(789019),
            ..ten_k()
        };
        assert_eq!(
            filing.edgar_url(),
            "https://www.sec.gov/Archives/edgar/data/789019/000095017024087843/msft-20240630.htm"
        );
    }

    #[test]
    fn edgar_url_without_a_cik_falls_back_to_the_accession_prefix() {
        let filing = EdgarFiling {
            cik: None,
            ..ten_k()
        };
        assert_eq!(
            filing.edgar_url(),
            "https://www.sec.gov/Archives/edgar/data/320193/000032019325000079/aapl-20250927.htm"
        );
    }

    #[test]
    fn edgar_url_without_a_primary_document_links_the_full_text() {
        let filing = EdgarFiling {
            primary_document: None,
            ..ten_k()
        };
        assert_eq!(
            filing.edgar_url(),
            "https://www.sec.gov/Archives/edgar/data/320193/0000320193-25-000079.txt"
        );
    }
}

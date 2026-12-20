//! 13F-HR institutional holdings parsed from the filed information table XML.
//!
//! The information table is a sibling document of the 13F cover page, so a
//! fetch costs one submissions call, one index lookup, and one document fetch.

use super::xml::{self, XmlNode};
use crate::adapters::edgar::build_client;
use chrono::NaiveDate;
use finance_query_base::OptionType;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::init;
use finance_query_base::models::filings::{EdgarFiling, InstitutionalHolding};

/// The form carrying a full information table. `13F-NT` (notice) never has
/// one, and a `13F-HR/A` may list only the holdings it adds.
const HOLDINGS_FORM: &str = "13F-HR";
const HOLDINGS_AMENDMENT: &str = "13F-HR/A";

/// The newest original 13F-HR among `recent` (newest first). An amendment is
/// taken only when the filer has no original in the list: a "new holdings"
/// amendment lists just the positions it adds, so it can't stand in for the
/// full table.
fn latest_holdings_filing(recent: Vec<EdgarFiling>) -> Option<EdgarFiling> {
    let mut amendment = None;
    for filing in recent {
        if filing.form == HOLDINGS_FORM {
            return Some(filing);
        }
        if amendment.is_none() && filing.form == HOLDINGS_AMENDMENT {
            amendment = Some(filing);
        }
    }
    amendment
}

/// SEC switched the information table `value` from thousands of dollars to
/// dollars for filings made from this date.
const DOLLARS_FROM: Option<NaiveDate> = NaiveDate::from_ymd_opt(2023, 1, 3);

fn info_table_to_holding(
    row: &XmlNode,
    accession_number: &Option<String>,
    report_date: Option<NaiveDate>,
    value_scale: Option<f64>,
) -> InstitutionalHolding {
    init!(InstitutionalHolding {
        issuer_name: row.text_at(&["nameOfIssuer"]),
        title_of_class: row.text_at(&["titleOfClass"]),
        cusip: row.text_at(&["cusip"]),
        value: row
            .number_at(&["value"])
            .zip(value_scale)
            .map(|(value, scale)| value * scale),
        shares: row.number_at(&["shrsOrPrnAmt", "sshPrnamt"]),
        share_type: row
            .text_at(&["shrsOrPrnAmt", "sshPrnamtType"])
            .and_then(|t| t.parse().ok()),
        put_call: row.text_at(&["putCall"]).and_then(|p| {
            match p.to_ascii_uppercase().as_str() {
                "CALL" => Some(OptionType::Call),
                "PUT" => Some(OptionType::Put),
                _ => None,
            }
        }),
        investment_discretion: row.text_at(&["investmentDiscretion"]),
        voting_sole: row.number_at(&["votingAuthority", "Sole"]),
        voting_shared: row.number_at(&["votingAuthority", "Shared"]),
        voting_none: row.number_at(&["votingAuthority", "None"]),
        accession_number: accession_number.clone(),
        report_date,
    })
}

/// Parse a 13F information table into its position rows, with `value` in
/// dollars for a filing made on `filed`.
pub(crate) fn parse_information_table(
    bytes: &[u8],
    accession_number: Option<String>,
    report_date: Option<NaiveDate>,
    filed: Option<NaiveDate>,
) -> Result<Vec<InstitutionalHolding>> {
    let value_scale = filed.map(|filed| {
        if Some(filed) < DOLLARS_FROM {
            1000.0
        } else {
            1.0
        }
    });
    let doc = xml::parse(bytes)?;
    // `infoTable` sits directly under the root in practice, but scanning
    // descendants keeps the parse working if a wrapper element is added.
    let mut rows = Vec::new();
    doc.descendants("infoTable", &mut rows);
    Ok(rows
        .into_iter()
        .map(|row| info_table_to_holding(row, &accession_number, report_date, value_scale))
        .collect())
}

/// Pick the information table from a 13F filing's index listing.
///
/// The cover page (`primary_doc.xml`) is the other XML in the directory and
/// carries no positions, so it is excluded by name rather than by guessing.
pub(crate) fn pick_information_table(names: &[String]) -> Option<&String> {
    let is_candidate = |n: &&String| {
        let lower = n.to_ascii_lowercase();
        lower.ends_with(".xml") && !lower.starts_with("xsl") && !lower.ends_with("-index.xml")
    };
    names
        .iter()
        .filter(is_candidate)
        .find(|n| n.to_ascii_lowercase().contains("infotable"))
        .or_else(|| {
            names
                .iter()
                .filter(is_candidate)
                .find(|n| !n.to_ascii_lowercase().contains("primary_doc"))
        })
}

/// Fetch and parse the latest 13F-HR information table filed by `symbol`'s CIK.
pub async fn fetch_institutional_holdings_response(
    symbol: &str,
) -> Result<Vec<InstitutionalHolding>> {
    // One client for all three requests (CIK lookup, index, document) so the
    // connection pool survives the whole call.
    let client = build_client()?;
    let cik = client.resolve_cik(symbol).await?;
    let subs = client.submissions(cik).await?;
    let filing = latest_holdings_filing(subs.filings.map(|f| f.recent).unwrap_or_default())
        .ok_or_else(|| {
            FinanceError::symbol_not_found(
                symbol,
                format!("{symbol} has no 13F-HR filing on EDGAR"),
            )
        })?;

    let accession = filing.accession_number.clone();
    let index = client.filing_index_under(cik, &accession).await?;
    let names: Vec<String> = index
        .directory
        .item
        .into_iter()
        .map(|item| item.name)
        .collect();
    let doc_name = pick_information_table(&names).ok_or_else(|| {
        FinanceError::response_structure(
            "informationTable",
            format!("13F filing {accession} has no information table document"),
        )
    })?;

    let url = format!(
        "https://www.sec.gov/Archives/edgar/data/{cik}/{}/{doc_name}",
        accession.replace('-', "")
    );
    let bytes = client.get_document(&url).await?;
    parse_information_table(
        &bytes,
        Some(accession),
        filing.report_date,
        filing.filing_date,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query_base::models::filings::ShareType;

    const TABLE: &[u8] = br#"<?xml version="1.0"?>
    <informationTable xmlns="http://www.sec.gov/edgar/document/thirteenf/informationtable">
      <infoTable>
        <nameOfIssuer>APPLE INC</nameOfIssuer>
        <titleOfClass>COM</titleOfClass>
        <cusip>037833100</cusip>
        <value>174346000</value>
        <shrsOrPrnAmt><sshPrnamt>915560382</sshPrnamt><sshPrnamtType>SH</sshPrnamtType></shrsOrPrnAmt>
        <investmentDiscretion>DFND</investmentDiscretion>
        <votingAuthority><Sole>915560382</Sole><Shared>0</Shared><None>0</None></votingAuthority>
      </infoTable>
      <infoTable>
        <nameOfIssuer>COCA COLA CO</nameOfIssuer>
        <titleOfClass>COM</titleOfClass>
        <cusip>191216100</cusip>
        <value>25464000</value>
        <shrsOrPrnAmt><sshPrnamt>400000000</sshPrnamt><sshPrnamtType>SH</sshPrnamtType></shrsOrPrnAmt>
        <putCall>CALL</putCall>
        <votingAuthority><Sole>0</Sole><Shared>400000000</Shared><None>0</None></votingAuthority>
      </infoTable>
    </informationTable>"#;

    #[test]
    fn parses_every_position_row() {
        let rows = parse_information_table(
            TABLE,
            Some("0000950123-24-001".into()),
            NaiveDate::from_ymd_opt(2024, 3, 31),
            NaiveDate::from_ymd_opt(2024, 5, 15),
        )
        .unwrap();

        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].issuer_name.as_deref(), Some("APPLE INC"));
        assert_eq!(rows[0].cusip.as_deref(), Some("037833100"));
        assert_eq!(rows[0].value, Some(174_346_000.0));
        assert_eq!(rows[0].shares, Some(915_560_382.0));
        assert_eq!(rows[0].share_type, Some(ShareType::Shares));
        assert_eq!(rows[0].investment_discretion.as_deref(), Some("DFND"));
        assert_eq!(rows[0].voting_sole, Some(915_560_382.0));
        assert_eq!(rows[0].report_date, NaiveDate::from_ymd_opt(2024, 3, 31));
        assert_eq!(
            rows[0].accession_number.as_deref(),
            Some("0000950123-24-001")
        );
    }

    #[test]
    fn values_filed_before_2023_are_scaled_from_thousands() {
        let filed = |date| parse_information_table(TABLE, None, None, date).unwrap()[0].value;
        assert_eq!(
            filed(NaiveDate::from_ymd_opt(2022, 11, 14)),
            Some(174_346_000_000.0)
        );
        assert_eq!(
            filed(NaiveDate::from_ymd_opt(2023, 1, 3)),
            Some(174_346_000.0)
        );
        assert_eq!(filed(None), None);
    }

    #[test]
    fn carries_option_and_shared_voting_details() {
        let rows = parse_information_table(TABLE, None, None, None).unwrap();
        assert_eq!(rows[1].put_call, Some(OptionType::Call));
        assert_eq!(rows[1].voting_shared, Some(400_000_000.0));
        assert_eq!(rows[1].voting_sole, Some(0.0));
        assert_eq!(rows[1].investment_discretion, None);
    }

    #[test]
    fn parses_namespace_prefixed_tables() {
        let prefixed = br#"<ns1:informationTable xmlns:ns1="x">
          <ns1:infoTable><ns1:cusip>037833100</ns1:cusip><ns1:value>5</ns1:value></ns1:infoTable>
        </ns1:informationTable>"#;
        let rows = parse_information_table(prefixed, None, None, None).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].cusip.as_deref(), Some("037833100"));
    }

    #[test]
    fn prefers_the_information_table_over_the_cover_page() {
        let names: Vec<String> = [
            "xslForm13F_X02/infotable.xml",
            "0000950123-24-001-index.xml",
            "primary_doc.xml",
            "form13fInfoTable.xml",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(
            pick_information_table(&names).map(String::as_str),
            Some("form13fInfoTable.xml")
        );
    }

    /// Older filings name the table arbitrarily; anything that is not the cover
    /// page is still a better guess than giving up.
    #[test]
    fn falls_back_to_the_non_cover_xml() {
        let names: Vec<String> = ["primary_doc.xml", "holdings2019.xml"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(
            pick_information_table(&names).map(String::as_str),
            Some("holdings2019.xml")
        );
        assert_eq!(
            pick_information_table(&["primary_doc.xml".to_string()]),
            None
        );
    }

    fn filing(form: &str, accession: &str) -> EdgarFiling {
        serde_json::from_value(serde_json::json!({
            "accessionNumber": accession,
            "form": form,
            "isXbrl": false,
            "isInlineXbrl": false,
        }))
        .unwrap()
    }

    #[test]
    fn an_amendment_does_not_stand_in_for_the_latest_full_table() {
        let recent = vec![
            filing("13F-HR/A", "amendment"),
            filing("13F-NT", "notice"),
            filing("13F-HR", "original"),
            filing("13F-HR", "older"),
        ];
        let picked = latest_holdings_filing(recent).map(|f| f.accession_number);
        assert_eq!(picked.as_deref(), Some("original"));
    }

    #[test]
    fn an_amendment_is_used_when_there_is_no_original() {
        let recent = vec![filing("13F-NT", "notice"), filing("13F-HR/A", "amendment")];
        let picked = latest_holdings_filing(recent).map(|f| f.accession_number);
        assert_eq!(picked.as_deref(), Some("amendment"));
        assert!(latest_holdings_filing(vec![filing("10-K", "x")]).is_none());
    }

    #[test]
    fn empty_table_yields_no_rows() {
        let empty = br#"<informationTable></informationTable>"#;
        assert!(
            parse_information_table(empty, None, None, None)
                .unwrap()
                .is_empty()
        );
    }
}

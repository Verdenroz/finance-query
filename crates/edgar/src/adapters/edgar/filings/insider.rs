//! Form 3/4/5 insider transactions parsed from the filed ownership XML.
//!
//! EDGAR's JSON APIs only list these filings; the transaction detail lives in
//! the filing's XML document, so each filing costs one document fetch on top of
//! the shared submissions call, plus an index lookup when SEC names no document.

use finance_query_base::init;
use finance_query_base::support::common::dates::parse_date;

use super::batch::read_each;
use super::xml::{self, XmlNode};
use crate::adapters::edgar::client::EdgarClient;
use crate::adapters::edgar::{attributed, build_client};
use finance_query_base::error::Result;
use finance_query_base::models::filings::{
    EdgarFiling, InsiderHolding, InsiderStatement, InsiderTrade, ReportingOwner,
};

/// Forms that report insider ownership changes, amendments included.
const OWNERSHIP_FORMS: [&str; 6] = ["3", "4", "5", "3/A", "4/A", "5/A"];

/// Forms that state what a new insider owns, corrections included.
const INITIAL_FORMS: [&str; 2] = ["3", "3/A"];

/// A flag element is `1`/`true` when set; anything else (including absent) is false.
fn flag(node: &XmlNode, path: &[&str]) -> bool {
    matches!(
        node.text_at(path).as_deref(),
        Some("1") | Some("true") | Some("TRUE")
    )
}

/// Map one `<nonDerivativeTransaction>` / `<derivativeTransaction>` element.
fn transaction_to_trade(tx: &XmlNode, header: &InsiderTrade, is_derivative: bool) -> InsiderTrade {
    init!(InsiderTrade {
        security_title: tx.text_at(&["securityTitle", "value"]),
        transaction_date: tx
            .text_at(&["transactionDate", "value"])
            .as_deref()
            .and_then(parse_date),
        transaction_code: tx
            .text_at(&["transactionCoding", "transactionCode"])
            .and_then(|c| c.parse().ok()),
        acquired_disposed: tx
            .text_at(&[
                "transactionAmounts",
                "transactionAcquiredDisposedCode",
                "value",
            ])
            .and_then(|a| a.parse().ok()),
        shares: tx.number_at(&["transactionAmounts", "transactionShares", "value"]),
        price_per_share: tx.number_at(&["transactionAmounts", "transactionPricePerShare", "value"]),
        shares_owned_after: tx.number_at(&[
            "postTransactionAmounts",
            "sharesOwnedFollowingTransaction",
            "value",
        ]),
        is_derivative: Some(is_derivative),
        ..header.clone()
    })
}

/// Parse one ownership document into its transaction lines.
///
/// A Form 3 (initial statement of holdings) reports positions rather than
/// transactions, so it legitimately yields no rows.
#[cfg(test)]
fn parse_ownership_document(
    bytes: &[u8],
    accession_number: Option<String>,
    url: Option<String>,
) -> Result<Vec<InsiderTrade>> {
    Ok(ownership_trades(&xml::parse(bytes)?, accession_number, url))
}

/// The issuer CIK an ownership document reports on.
fn issuer_cik(doc: &XmlNode) -> Option<u64> {
    doc.text_at(&["issuer", "issuerCik"])?.trim().parse().ok()
}

/// Whether an ownership document reports on the company with `cik`.
///
/// A company's submissions list every Form 3/4/5 it is a party to, so a
/// company that is itself a director or 10% owner elsewhere also lists the
/// filings about that other issuer's stock. A document without an issuer CIK
/// is kept.
fn reports_on(doc: &XmlNode, cik: u64) -> bool {
    issuer_cik(doc).is_none_or(|issuer| issuer == cik)
}

fn reporting_owners(doc: &XmlNode) -> Vec<ReportingOwner> {
    let relationship = |owner: &XmlNode, name| flag(owner, &["reportingOwnerRelationship", name]);
    doc.children_named("reportingOwner")
        .map(|owner| {
            init!(ReportingOwner {
                name: owner.text_at(&["reportingOwnerId", "rptOwnerName"]),
                cik: owner
                    .text_at(&["reportingOwnerId", "rptOwnerCik"])
                    .and_then(|cik| cik.parse().ok()),
                is_director: relationship(owner, "isDirector"),
                is_officer: relationship(owner, "isOfficer"),
                is_ten_percent_owner: relationship(owner, "isTenPercentOwner"),
                officer_title: owner.text_at(&["reportingOwnerRelationship", "officerTitle"]),
            })
        })
        .collect()
}

fn holding(entry: &XmlNode, is_derivative: bool) -> InsiderHolding {
    let date = |name| {
        entry
            .text_at(&[name, "value"])
            .as_deref()
            .and_then(parse_date)
    };
    init!(InsiderHolding {
        security_title: entry.text_at(&["securityTitle", "value"]),
        is_derivative,
        shares: entry.number_at(&[
            "postTransactionAmounts",
            "sharesOwnedFollowingTransaction",
            "value",
        ]),
        is_direct: entry
            .text_at(&["ownershipNature", "directOrIndirectOwnership", "value"])
            .map(|code| code == "D"),
        ownership_nature: entry.text_at(&["ownershipNature", "natureOfOwnership", "value"]),
        exercise_price: entry.number_at(&["conversionOrExercisePrice", "value"]),
        exercise_date: date("exerciseDate"),
        expiration_date: date("expirationDate"),
        underlying_security: entry.text_at(&[
            "underlyingSecurity",
            "underlyingSecurityTitle",
            "value",
        ]),
        underlying_shares: entry.number_at(&[
            "underlyingSecurity",
            "underlyingSecurityShares",
            "value",
        ]),
    })
}

fn initial_statement(doc: &XmlNode, filing: &EdgarFiling, url: String) -> InsiderStatement {
    let holdings = [
        ("nonDerivativeTable", "nonDerivativeHolding", false),
        ("derivativeTable", "derivativeHolding", true),
    ]
    .into_iter()
    .flat_map(|(table, element, derivative)| {
        doc.children_named(table)
            .flat_map(move |table| table.children_named(element))
            .map(move |entry| holding(entry, derivative))
    })
    .collect();
    init!(InsiderStatement {
        symbol: doc.text_at(&["issuer", "issuerTradingSymbol"]),
        issuer_name: doc.text_at(&["issuer", "issuerName"]),
        reporting_owners: reporting_owners(doc),
        event_date: doc
            .text_at(&["periodOfReport"])
            .as_deref()
            .and_then(parse_date),
        filing_date: filing.filing_date,
        form_type: doc.text_at(&["documentType"]),
        accession_number: Some(filing.accession_number.clone()),
        url: Some(url),
        holdings,
    })
}

fn ownership_trades(
    doc: &XmlNode,
    accession_number: Option<String>,
    url: Option<String>,
) -> Vec<InsiderTrade> {
    let reporting_owners = reporting_owners(doc);
    let first = reporting_owners.first();
    let header = init!(InsiderTrade {
        symbol: doc.text_at(&["issuer", "issuerTradingSymbol"]),
        issuer_name: doc.text_at(&["issuer", "issuerName"]),
        insider_name: first.and_then(|o| o.name.clone()),
        insider_cik: first.and_then(|o| o.cik),
        is_director: first.map(|o| o.is_director),
        is_officer: first.map(|o| o.is_officer),
        is_ten_percent_owner: first.map(|o| o.is_ten_percent_owner),
        officer_title: first.and_then(|o| o.officer_title.clone()),
        form_type: doc.text_at(&["documentType"]),
        accession_number,
        url,
        reporting_owners,
        ..Default::default()
    });

    let mut trades = Vec::new();
    for (table, derivative) in [("nonDerivativeTable", false), ("derivativeTable", true)] {
        let Some(table) = doc.child(table) else {
            continue;
        };
        let element = if derivative {
            "derivativeTransaction"
        } else {
            "nonDerivativeTransaction"
        };
        trades.extend(
            table
                .children_named(element)
                .map(|tx| transaction_to_trade(tx, &header, derivative)),
        );
    }
    trades
}

/// Pick the filed ownership XML from a filing's index listing.
///
/// The `xsl*/` entries are SEC's human-readable renderings of the same
/// document, and `*-index.xml` is the directory itself. Neither parses as an
/// ownership document.
pub(crate) fn pick_ownership_xml(names: &[String]) -> Option<&String> {
    names.iter().find(|n| {
        let lower = n.to_ascii_lowercase();
        lower.ends_with(".xml") && !lower.starts_with("xsl") && !lower.ends_with("-index.xml")
    })
}

/// Fetch and parse recent Form 3/4/5 filings for a symbol, newest first.
///
/// Only transactions in the symbol's own stock come back. Filings in which
/// the company is the reporting owner of another issuer's stock are read,
/// and count against `limit`, but yield no rows.
pub async fn fetch_insider_trades_response(symbol: &str, limit: u32) -> Result<Vec<InsiderTrade>> {
    // One client for the whole call: `limit` filings cost a request each, and
    // a fresh client per request discards the pool before it is ever reused.
    let client = build_client()?;
    let client = &client;
    let cik = client.resolve_cik(symbol).await?;
    let filings = recent_filings(client, cik, &OWNERSHIP_FORMS, limit).await?;
    let filings = read_each(filings, |filing| async move {
        let document = ownership_document(client, cik, &filing).await?;
        Ok(document.map_or_else(Vec::new, |(doc, url)| {
            ownership_trades(&doc, Some(filing.accession_number), Some(url))
        }))
    })
    .await?;
    Ok(filings.into_iter().flatten().collect())
}

/// What a company's newest insiders owned when they became insiders.
///
/// Reads the newest `limit` Form 3 filings on the company's recent list, one
/// request each, newest first. A new director or officer who owns nothing comes
/// back with no holdings. `Filings::insider_trades` returns their later trades.
///
/// # Example
///
/// ```no_run
/// use finance_query::edgar;
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// edgar::init("user@example.com")?;
/// for statement in edgar::initial_insider_holdings("AAPL", 5).await? {
///     for owner in &statement.reporting_owners {
///         println!("{:?} {:?}", owner.name, owner.officer_title);
///     }
///     for holding in &statement.holdings {
///         println!("  {:?} {:?}", holding.security_title, holding.shares);
///     }
/// }
/// # Ok(())
/// # }
/// ```
///
/// # Errors
///
/// Returns an error for an unknown symbol, a failed request, or when none of
/// the filings can be read.
pub async fn initial_insider_holdings(symbol: &str, limit: u32) -> Result<Vec<InsiderStatement>> {
    attributed(async {
        let client = build_client()?;
        let client = &client;
        let cik = client.resolve_cik(symbol).await?;
        let filings = recent_filings(client, cik, &INITIAL_FORMS, limit).await?;
        let statements = read_each(filings, |filing| async move {
            let document = ownership_document(client, cik, &filing).await?;
            Ok(document.map(|(doc, url)| initial_statement(&doc, &filing, url)))
        })
        .await?;
        Ok(statements.into_iter().flatten().collect())
    })
    .await
}

async fn recent_filings(
    client: &EdgarClient,
    cik: u64,
    forms: &[&str],
    limit: u32,
) -> Result<Vec<EdgarFiling>> {
    let submissions = client.submissions(cik).await?;
    let recent = submissions.filings.map(|f| f.recent).unwrap_or_default();
    Ok(recent
        .into_iter()
        .filter(|f| forms.contains(&f.form.as_str()))
        .take(limit as usize)
        .collect())
}

/// SEC lists its human-readable rendering (`xslF345X05/form4.xml`) as the
/// primary document. The filed XML sits beside that folder under the same name.
fn filed_xml(primary_document: &str) -> Option<&str> {
    let (folder, name) = primary_document.split_once('/')?;
    (folder.starts_with("xsl") && name.ends_with(".xml")).then_some(name)
}

/// The filed XML and its URL, or `None` when there is none or it is about
/// another issuer's stock.
async fn ownership_document(
    client: &EdgarClient,
    cik: u64,
    filing: &EdgarFiling,
) -> Result<Option<(XmlNode, String)>> {
    let accession = &filing.accession_number;
    let name = match filing.primary_document.as_deref().and_then(filed_xml) {
        Some(name) => name.to_string(),
        None => {
            let index = client.filing_index_under(cik, accession).await?;
            let names: Vec<String> = index.directory.item.into_iter().map(|i| i.name).collect();
            match pick_ownership_xml(&names) {
                Some(name) => name.clone(),
                None => return Ok(None),
            }
        }
    };
    let url = format!(
        "https://www.sec.gov/Archives/edgar/data/{cik}/{}/{name}",
        accession.replace('-', "")
    );
    let doc = xml::parse(&client.get_document(&url).await?)?;
    Ok(reports_on(&doc, cik).then_some((doc, url)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;
    use finance_query_base::models::filings::{AcquiredDisposed, TransactionCode};

    const FORM4: &[u8] = br#"<?xml version="1.0"?>
    <ownershipDocument>
      <documentType>4</documentType>
      <issuer>
        <issuerCik>0000320193</issuerCik>
        <issuerName>Apple Inc.</issuerName>
        <issuerTradingSymbol>AAPL</issuerTradingSymbol>
      </issuer>
      <reportingOwner>
        <reportingOwnerId>
          <rptOwnerCik>0001214128</rptOwnerCik>
          <rptOwnerName>COOK TIMOTHY D</rptOwnerName>
        </reportingOwnerId>
        <reportingOwnerRelationship>
          <isDirector>1</isDirector>
          <isOfficer>1</isOfficer>
          <isTenPercentOwner>0</isTenPercentOwner>
          <officerTitle>Chief Executive Officer</officerTitle>
        </reportingOwnerRelationship>
      </reportingOwner>
      <nonDerivativeTable>
        <nonDerivativeTransaction>
          <securityTitle><value>Common Stock</value></securityTitle>
          <transactionDate><value>2024-04-01</value></transactionDate>
          <transactionCoding><transactionFormType>4</transactionFormType><transactionCode>S</transactionCode></transactionCoding>
          <transactionAmounts>
            <transactionShares><value>511000</value></transactionShares>
            <transactionPricePerShare><value>170.1234</value></transactionPricePerShare>
            <transactionAcquiredDisposedCode><value>D</value></transactionAcquiredDisposedCode>
          </transactionAmounts>
          <postTransactionAmounts>
            <sharesOwnedFollowingTransaction><value>3280000</value></sharesOwnedFollowingTransaction>
          </postTransactionAmounts>
        </nonDerivativeTransaction>
      </nonDerivativeTable>
      <derivativeTable>
        <derivativeTransaction>
          <securityTitle><value>Restricted Stock Unit</value></securityTitle>
          <transactionDate><value>2024-04-01</value></transactionDate>
          <transactionCoding><transactionCode>M</transactionCode></transactionCoding>
          <transactionAmounts>
            <transactionShares><value>1000</value></transactionShares>
            <transactionAcquiredDisposedCode><value>A</value></transactionAcquiredDisposedCode>
          </transactionAmounts>
        </derivativeTransaction>
      </derivativeTable>
    </ownershipDocument>"#;

    #[test]
    fn a_filing_about_another_issuer_is_not_reported() {
        let doc = xml::parse(FORM4).unwrap();
        assert!(reports_on(&doc, 320193));
        assert!(!reports_on(&doc, 1067983));
    }

    #[test]
    fn a_filing_without_an_issuer_cik_is_kept() {
        let doc = xml::parse(
            br#"<ownershipDocument><issuer><issuerTradingSymbol>AAPL</issuerTradingSymbol></issuer></ownershipDocument>"#,
        )
        .unwrap();
        assert!(reports_on(&doc, 1067983));
    }

    #[test]
    fn parses_both_transaction_tables_with_shared_header() {
        let trades =
            parse_ownership_document(FORM4, Some("0000320193-24-000123".into()), None).unwrap();

        assert_eq!(trades.len(), 2);
        for t in &trades {
            assert_eq!(t.symbol.as_deref(), Some("AAPL"));
            assert_eq!(t.insider_name.as_deref(), Some("COOK TIMOTHY D"));
            assert_eq!(t.form_type.as_deref(), Some("4"));
            assert_eq!(t.accession_number.as_deref(), Some("0000320193-24-000123"));
            assert_eq!(t.is_director, Some(true));
            assert_eq!(t.is_officer, Some(true));
            assert_eq!(t.is_ten_percent_owner, Some(false));
            assert_eq!(t.officer_title.as_deref(), Some("Chief Executive Officer"));
        }
    }

    #[test]
    fn maps_transaction_detail_and_flags_derivatives() {
        let trades = parse_ownership_document(FORM4, None, None).unwrap();

        let sale = &trades[0];
        assert_eq!(sale.is_derivative, Some(false));
        assert_eq!(sale.security_title.as_deref(), Some("Common Stock"));
        assert_eq!(sale.transaction_date, NaiveDate::from_ymd_opt(2024, 4, 1));
        assert_eq!(sale.transaction_code, Some(TransactionCode::Sale));
        assert_eq!(sale.acquired_disposed, Some(AcquiredDisposed::Disposed));
        assert_eq!(sale.shares, Some(511_000.0));
        assert_eq!(sale.price_per_share, Some(170.1234));
        assert_eq!(sale.shares_owned_after, Some(3_280_000.0));

        let exercise = &trades[1];
        assert_eq!(exercise.is_derivative, Some(true));
        assert_eq!(exercise.transaction_code, Some(TransactionCode::Exercise));
        assert_eq!(exercise.acquired_disposed, Some(AcquiredDisposed::Acquired));
        assert_eq!(exercise.price_per_share, None);
    }

    /// A Form 3 lists holdings, not transactions. An empty result is correct,
    /// not a parse failure.
    #[test]
    fn form_3_without_transactions_yields_no_rows() {
        let form3 = br#"<ownershipDocument>
            <documentType>3</documentType>
            <issuer><issuerTradingSymbol>AAPL</issuerTradingSymbol></issuer>
            <nonDerivativeTable>
              <nonDerivativeHolding>
                <securityTitle><value>Common Stock</value></securityTitle>
              </nonDerivativeHolding>
            </nonDerivativeTable>
        </ownershipDocument>"#;
        assert!(
            parse_ownership_document(form3, None, None)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn everyone_on_a_joint_filing_is_listed_once_per_trade() {
        let doc = br#"<ownershipDocument><documentType>4</documentType>
            <reportingOwner>
              <reportingOwnerId><rptOwnerCik>0001</rptOwnerCik><rptOwnerName>Fund LP</rptOwnerName></reportingOwnerId>
              <reportingOwnerRelationship><isTenPercentOwner>1</isTenPercentOwner></reportingOwnerRelationship>
            </reportingOwner>
            <reportingOwner>
              <reportingOwnerId><rptOwnerCik>0002</rptOwnerCik><rptOwnerName>DOE JANE</rptOwnerName></reportingOwnerId>
              <reportingOwnerRelationship><isDirector>true</isDirector></reportingOwnerRelationship>
            </reportingOwner>
            <nonDerivativeTable><nonDerivativeTransaction>
              <transactionAmounts><transactionShares><value>5</value></transactionShares></transactionAmounts>
            </nonDerivativeTransaction></nonDerivativeTable>
        </ownershipDocument>"#;
        let trades = parse_ownership_document(doc, None, None).unwrap();

        assert_eq!(trades.len(), 1);
        assert_eq!(trades[0].insider_name.as_deref(), Some("Fund LP"));
        let owners = &trades[0].reporting_owners;
        assert_eq!(owners.len(), 2);
        assert!(owners[0].is_ten_percent_owner && !owners[0].is_director);
        assert_eq!(owners[1].name.as_deref(), Some("DOE JANE"));
        assert_eq!(owners[1].cik, Some(2));
        assert!(owners[1].is_director);
    }

    fn form_3(tables: &str) -> InsiderStatement {
        let doc = format!(
            "<ownershipDocument><documentType>3</documentType>\
             <periodOfReport>2026-03-02</periodOfReport>\
             <issuer><issuerTradingSymbol>AAPL</issuerTradingSymbol></issuer>\
             <reportingOwner><reportingOwnerId><rptOwnerName>DOE JANE</rptOwnerName></reportingOwnerId>\
             <reportingOwnerRelationship><isOfficer>1</isOfficer><officerTitle>CFO</officerTitle></reportingOwnerRelationship>\
             </reportingOwner>{tables}</ownershipDocument>"
        );
        let filing: EdgarFiling = serde_json::from_value(serde_json::json!({
            "accessionNumber": "0000320193-26-000009", "filingDate": "2026-03-05",
            "form": "3", "isXbrl": false, "isInlineXbrl": false
        }))
        .unwrap();
        initial_statement(&xml::parse(doc.as_bytes()).unwrap(), &filing, "u".into())
    }

    #[test]
    fn a_form_3_lists_shares_and_options_with_how_they_are_held() {
        let statement = form_3(
            "<nonDerivativeTable><nonDerivativeHolding>\
               <securityTitle><value>Common Stock</value></securityTitle>\
               <postTransactionAmounts><sharesOwnedFollowingTransaction><value>1,200</value></sharesOwnedFollowingTransaction></postTransactionAmounts>\
               <ownershipNature><directOrIndirectOwnership><value>I</value></directOrIndirectOwnership>\
               <natureOfOwnership><value>By Trust</value></natureOfOwnership></ownershipNature>\
             </nonDerivativeHolding></nonDerivativeTable>\
             <derivativeTable><derivativeHolding>\
               <securityTitle><value>Stock Option</value></securityTitle>\
               <conversionOrExercisePrice><value>150.5</value></conversionOrExercisePrice>\
               <exerciseDate><footnoteId id=\"F1\"/></exerciseDate>\
               <expirationDate><value>2031-01-15</value></expirationDate>\
               <underlyingSecurity><underlyingSecurityTitle><value>Common Stock</value></underlyingSecurityTitle>\
               <underlyingSecurityShares><value>5000</value></underlyingSecurityShares></underlyingSecurity>\
               <ownershipNature><directOrIndirectOwnership><value>D</value></directOrIndirectOwnership></ownershipNature>\
             </derivativeHolding></derivativeTable>",
        );

        assert_eq!(statement.event_date, NaiveDate::from_ymd_opt(2026, 3, 2));
        assert_eq!(statement.filing_date, NaiveDate::from_ymd_opt(2026, 3, 5));
        assert_eq!(
            statement.reporting_owners[0].officer_title.as_deref(),
            Some("CFO")
        );
        let [stock, option] = &statement.holdings[..] else {
            panic!("{:?}", statement.holdings);
        };
        assert_eq!(stock.shares, Some(1200.0));
        assert_eq!(stock.is_direct, Some(false));
        assert_eq!(stock.ownership_nature.as_deref(), Some("By Trust"));
        assert!(option.is_derivative);
        assert_eq!(option.exercise_price, Some(150.5));
        assert_eq!(option.exercise_date, None);
        assert_eq!(option.expiration_date, NaiveDate::from_ymd_opt(2031, 1, 15));
        assert_eq!(option.underlying_shares, Some(5000.0));
        assert_eq!(option.is_direct, Some(true));
    }

    #[test]
    fn a_new_insider_who_owns_nothing_is_still_reported() {
        let statement = form_3("<noSecuritiesOwned>1</noSecuritiesOwned>");
        assert_eq!(
            statement.reporting_owners[0].name.as_deref(),
            Some("DOE JANE")
        );
        assert!(statement.holdings.is_empty());
    }

    #[test]
    fn the_filed_xml_is_named_by_the_rendered_one() {
        assert_eq!(
            filed_xml("xslF345X05/wk-form4_1729029849.xml"),
            Some("wk-form4_1729029849.xml")
        );
        for other in ["wk-form4.xml", "doc4.html", "0001.txt", "docs/form4.xml"] {
            assert_eq!(filed_xml(other), None, "{other}");
        }
    }

    #[test]
    fn a_dollar_total_without_shares_leaves_shares_empty() {
        let doc = br#"<ownershipDocument><documentType>4</documentType>
            <derivativeTable><derivativeTransaction>
              <transactionAmounts>
                <transactionTotalValue><value>250000</value></transactionTotalValue>
              </transactionAmounts>
            </derivativeTransaction></derivativeTable>
        </ownershipDocument>"#;
        let trades = parse_ownership_document(doc, None, None).unwrap();
        assert_eq!(trades.len(), 1);
        assert_eq!(trades[0].shares, None);
    }

    #[test]
    fn picks_the_filed_xml_over_the_rendered_and_index_ones() {
        let names: Vec<String> = [
            "xslF345X03/wf-form4_171.xml",
            "0000320193-24-000123-index.xml",
            "wf-form4_171.xml",
            "primary_doc.html",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(
            pick_ownership_xml(&names).map(String::as_str),
            Some("wf-form4_171.xml")
        );
        assert_eq!(pick_ownership_xml(&[]), None);
    }

    #[test]
    fn missing_owner_block_degrades_to_empty_fields() {
        let doc = br#"<ownershipDocument><documentType>4</documentType>
            <nonDerivativeTable><nonDerivativeTransaction>
              <transactionAmounts><transactionShares><value>5</value></transactionShares></transactionAmounts>
            </nonDerivativeTransaction></nonDerivativeTable>
        </ownershipDocument>"#;
        let trades = parse_ownership_document(doc, None, None).unwrap();
        assert_eq!(trades.len(), 1);
        assert_eq!(trades[0].insider_name, None);
        assert_eq!(trades[0].is_officer, None);
        assert_eq!(trades[0].shares, Some(5.0));
    }
}

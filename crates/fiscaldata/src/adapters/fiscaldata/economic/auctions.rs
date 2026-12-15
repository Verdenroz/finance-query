//! US Treasury securities auctions, on the `ECONOMIC` capability.
//!
//! Two datasets share the FiscalData query grammar: `auctions_query` holds
//! every auction from announcement through settlement, and
//! `upcoming_auctions` holds the forward schedule.

use finance_query_base::NaiveDate;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::init;
use finance_query_base::models::economic::{
    TreasuryAuction, TreasuryAuctionQuery, TreasurySecurityType, UpcomingAuction,
};
use finance_query_base::support::common::dates::parse_date;

use super::super::client::{DATE_FIELD, RowQuery};
use super::super::models::FiscalRow;
use super::parse_value;

const AUCTIONS_DATASET: &str = "v1/accounting/od/auctions_query";
const UPCOMING_DATASET: &str = "v1/accounting/od/upcoming_auctions";

/// The curated slice of `auctions_query`'s ~110 columns: identity, terms, and
/// the bidder breakdown, dropping the settlement plumbing (CUSIP conversion
/// factors, PDF filenames, STRIPS minimums).
const AUCTION_FIELDS: &str = "record_date,cusip,security_type,security_term,auction_date,\
    issue_date,maturity_date,reopening,auction_format,int_rate,offering_amt,total_tendered,\
    total_accepted,bid_to_cover_ratio,high_yield,high_discnt_rate,high_investment_rate,\
    high_price,primary_dealer_accepted,direct_bidder_accepted,indirect_bidder_accepted,\
    comp_accepted,noncomp_accepted,soma_accepted,cash_management_bill_cmb,\
    inflation_index_security,floating_rate";

/// `announcemt_date` is Treasury's own spelling of the column.
const UPCOMING_FIELDS: &str = "record_date,security_type,security_term,reopening,cusip,\
    offering_amt,announcemt_date,auction_date,issue_date";

/// Auctions returned when the caller names no limit.
const DEFAULT_LIMIT: u32 = 100;

/// Ceiling on `limit`, which maps straight onto FiscalData's page size.
const MAX_LIMIT: u32 = 1_000;

/// The whole forward schedule is under a hundred rows, so one page covers it.
const UPCOMING_PAGE_SIZE: u32 = 1_000;

/// Reject a filter value that would be read as extra clauses. `,` separates
/// clauses in FiscalData's filter grammar and `:` separates their parts.
fn check_value(param: &str, value: &str) -> Result<()> {
    if value.contains([',', ':']) {
        return Err(FinanceError::invalid_parameter(
            param.to_string(),
            format!("'{value}' may not contain ',' or ':'"),
        ));
    }
    Ok(())
}

fn check_date(param: &str, value: &str) -> Result<()> {
    let bytes = value.as_bytes();
    let well_formed = bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit());
    if !well_formed {
        return Err(FinanceError::invalid_parameter(
            param.to_string(),
            format!("'{value}' is not a YYYY-MM-DD date"),
        ));
    }
    Ok(())
}

/// The `auctions_query` clauses that select one security class.
///
/// The dataset types TIPS, FRNs and cash management bills as plain notes,
/// bonds and bills and marks them with a `Yes`/`No` flag column.
fn type_clauses(security_type: TreasurySecurityType) -> Result<&'static str> {
    Ok(match security_type {
        TreasurySecurityType::Bill => "security_type:eq:Bill,cash_management_bill_cmb:eq:No",
        TreasurySecurityType::CashManagementBill => "cash_management_bill_cmb:eq:Yes",
        TreasurySecurityType::Note => {
            "security_type:eq:Note,inflation_index_security:eq:No,floating_rate:eq:No"
        }
        TreasurySecurityType::Bond => "security_type:eq:Bond,inflation_index_security:eq:No",
        TreasurySecurityType::Tips => "inflation_index_security:eq:Yes",
        TreasurySecurityType::Frn => "floating_rate:eq:Yes",
        _ => {
            return Err(FinanceError::invalid_parameter(
                "security_type",
                "unrecognised security type",
            ));
        }
    })
}

/// Compose one FiscalData row filter per requested security class, or a
/// single unrestricted one when `query` names none. The filter grammar has
/// no OR across columns, so each class is its own request.
fn build_filters(query: &TreasuryAuctionQuery) -> Result<Vec<Option<String>>> {
    let shared = shared_clauses(query)?;
    if query.security_types.is_empty() {
        return Ok(vec![(!shared.is_empty()).then(|| shared.join(","))]);
    }
    query
        .security_types
        .iter()
        .map(|&security_type| {
            let clauses: Vec<&str> = std::iter::once(type_clauses(security_type)?)
                .chain(shared.iter().map(String::as_str))
                .collect();
            Ok(Some(clauses.join(",")))
        })
        .collect()
}

/// The clauses every per-class filter carries: term and date range.
fn shared_clauses(query: &TreasuryAuctionQuery) -> Result<Vec<String>> {
    let mut clauses: Vec<String> = Vec::new();
    if let Some(security_term) = &query.security_term {
        check_value("security_term", security_term)?;
        clauses.push(format!("security_term:eq:{security_term}"));
    }
    if let Some(from) = &query.from {
        check_date("from", from)?;
        clauses.push(format!("auction_date:gte:{from}"));
    }
    if let Some(to) = &query.to {
        check_date("to", to)?;
        clauses.push(format!("auction_date:lte:{to}"));
    }
    Ok(clauses)
}

/// Read a column that carries text, treating FiscalData's `"null"` sentinel as
/// absent.
fn text(row: &FiscalRow, field: &str) -> Option<String> {
    let raw = row.get(field)?.trim();
    (!raw.is_empty() && !raw.eq_ignore_ascii_case("null")).then(|| raw.to_string())
}

fn date(row: &FiscalRow, field: &str) -> Option<NaiveDate> {
    parse_date(&text(row, field)?)
}

fn number(row: &FiscalRow, field: &str) -> Option<f64> {
    parse_value(row.get(field)?)
}

/// Read one of the `"Yes"`/`"No"` columns.
fn flag(row: &FiscalRow, field: &str) -> Option<bool> {
    match text(row, field)?.as_str() {
        "Yes" => Some(true),
        "No" => Some(false),
        _ => None,
    }
}

/// Read an `auctions_query` row's class, letting its flag columns override
/// the plain `security_type`.
fn auction_security_type(row: &FiscalRow) -> Option<TreasurySecurityType> {
    if flag(row, "cash_management_bill_cmb") == Some(true) {
        return Some(TreasurySecurityType::CashManagementBill);
    }
    if flag(row, "inflation_index_security") == Some(true) {
        return Some(TreasurySecurityType::Tips);
    }
    if flag(row, "floating_rate") == Some(true) {
        return Some(TreasurySecurityType::Frn);
    }
    text(row, "security_type")?.parse().ok()
}

/// Read an `upcoming_auctions` row's class, which spells TIPS and FRNs as
/// `"TIPS Note"`, `"TIPS Bond"` and `"FRN Note"`.
fn upcoming_security_type(row: &FiscalRow) -> Option<TreasurySecurityType> {
    let raw = text(row, "security_type")?;
    let class = raw.split_whitespace().next().unwrap_or_default();
    class.parse().ok()
}

fn to_auction(row: &FiscalRow) -> Option<TreasuryAuction> {
    Some(init!(TreasuryAuction {
        record_date: date(row, DATE_FIELD)?,
        cusip: text(row, "cusip")?,
        security_type: auction_security_type(row)?,
        security_term: text(row, "security_term")?,
        auction_date: date(row, "auction_date")?,
        issue_date: date(row, "issue_date")?,
        maturity_date: date(row, "maturity_date")?,
        reopening: flag(row, "reopening"),
        auction_format: text(row, "auction_format"),
        interest_rate: number(row, "int_rate"),
        offering_amount: number(row, "offering_amt"),
        total_tendered: number(row, "total_tendered"),
        total_accepted: number(row, "total_accepted"),
        bid_to_cover_ratio: number(row, "bid_to_cover_ratio"),
        high_yield: number(row, "high_yield"),
        high_discount_rate: number(row, "high_discnt_rate"),
        high_investment_rate: number(row, "high_investment_rate"),
        high_price: number(row, "high_price"),
        primary_dealer_accepted: number(row, "primary_dealer_accepted"),
        direct_bidder_accepted: number(row, "direct_bidder_accepted"),
        indirect_bidder_accepted: number(row, "indirect_bidder_accepted"),
        competitive_accepted: number(row, "comp_accepted"),
        noncompetitive_accepted: number(row, "noncomp_accepted"),
        federal_reserve_accepted: number(row, "soma_accepted"),
    }))
}

fn to_upcoming(row: &FiscalRow) -> Option<UpcomingAuction> {
    Some(init!(UpcomingAuction {
        record_date: date(row, DATE_FIELD)?,
        security_type: upcoming_security_type(row)?,
        security_term: text(row, "security_term")?,
        cusip: text(row, "cusip")?,
        reopening: flag(row, "reopening"),
        offering_amount: number(row, "offering_amt"),
        announcement_date: date(row, "announcemt_date")?,
        auction_date: date(row, "auction_date")?,
        issue_date: date(row, "issue_date")?,
    }))
}

/// Fetch auctions matching `query`, most recent auction date first.
pub(crate) async fn fetch_treasury_auctions_response(
    query: &TreasuryAuctionQuery,
) -> Result<Vec<TreasuryAuction>> {
    let limit = query.limit.unwrap_or(DEFAULT_LIMIT);
    if !(1..=MAX_LIMIT).contains(&limit) {
        return Err(FinanceError::invalid_parameter(
            "limit",
            format!("FiscalData serves 1 to {MAX_LIMIT} auctions, got {limit}"),
        ));
    }
    let filters = build_filters(query)?;
    let client = super::super::client()?;
    let pages = futures::future::try_join_all(filters.iter().map(|filter| async {
        client
            .rows(
                &RowQuery {
                    dataset: AUCTIONS_DATASET,
                    fields: AUCTION_FIELDS,
                    sort: "-auction_date",
                    filter: filter.as_deref(),
                    page_size: limit,
                },
                1,
            )
            .await
    }))
    .await?;

    Ok(newest_auctions(
        pages.iter().flat_map(|(rows, _)| rows),
        limit as usize,
    ))
}

/// Merge per-class rows into the `limit` most recent auctions.
fn newest_auctions<'a>(
    rows: impl Iterator<Item = &'a FiscalRow>,
    limit: usize,
) -> Vec<TreasuryAuction> {
    let mut auctions: Vec<TreasuryAuction> = rows.filter_map(to_auction).collect();
    auctions.sort_by(|a, b| b.auction_date.cmp(&a.auction_date));
    auctions.truncate(limit);
    auctions
}

/// Fetch the auctions Treasury has scheduled on or after today in US Eastern
/// time, soonest first.
pub(crate) async fn fetch_upcoming_auctions_response() -> Result<Vec<UpcomingAuction>> {
    let (rows, _) = super::super::client()?
        .rows(
            &RowQuery {
                dataset: UPCOMING_DATASET,
                fields: UPCOMING_FIELDS,
                sort: "-record_date",
                filter: None,
                page_size: UPCOMING_PAGE_SIZE,
            },
            1,
        )
        .await?;

    let today = chrono::Utc::now()
        .with_timezone(&chrono_tz::America::New_York)
        .date_naive();
    Ok(newest_schedule(&rows, today))
}

/// Keep the auctions of the newest published schedule held on or after
/// `today`, soonest first.
///
/// The dataset appends each week's schedule without retiring the last, so rows
/// below the newest record_date describe auctions already held, and the newest
/// schedule itself goes stale once its week passes. Expects `rows` ordered by
/// descending record_date.
fn newest_schedule(rows: &[FiscalRow], today: NaiveDate) -> Vec<UpcomingAuction> {
    let Some(newest) = rows.first().and_then(|row| text(row, DATE_FIELD)) else {
        return Vec::new();
    };
    let mut upcoming: Vec<UpcomingAuction> = rows
        .iter()
        .take_while(|row| text(row, DATE_FIELD).as_deref() == Some(newest.as_str()))
        .filter_map(to_upcoming)
        .filter(|auction| auction.auction_date >= today)
        .collect();
    upcoming.sort_by_key(|a| a.auction_date);
    upcoming
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query_base::error::FinanceError;
    use finance_query_base::providers::Provider;
    use finance_query_base::support::rate_limiter::RateLimiter;
    use std::sync::Arc;
    use std::time::Duration;

    use super::super::super::client::FiscalDataClient;

    fn test_client(base_url: &str) -> FiscalDataClient {
        FiscalDataClient::new(
            Duration::from_secs(5),
            Arc::new(RateLimiter::new(100.0)),
            base_url,
        )
        .unwrap()
    }

    fn row(pairs: &[(&str, &str)]) -> FiscalRow {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect()
    }

    fn bill_row() -> FiscalRow {
        row(&[
            ("record_date", "2026-09-01"),
            ("cusip", "912797UK1"),
            ("security_type", "Bill"),
            ("security_term", "6-Week"),
            ("auction_date", "2026-09-01"),
            ("issue_date", "2026-09-03"),
            ("maturity_date", "2026-10-15"),
            ("reopening", "Yes"),
            ("auction_format", "Single-Price"),
            ("int_rate", "null"),
            ("offering_amt", "85000000000"),
            ("total_tendered", "247263363500"),
            ("total_accepted", "90124268500"),
            ("bid_to_cover_ratio", "2.850000"),
            ("high_yield", "null"),
            ("high_discnt_rate", "3.735000"),
            ("high_investment_rate", "3.803000"),
            ("high_price", "99.564250"),
            ("soma_accepted", "5124268500"),
        ])
    }

    fn schedule_row(record_date: &str, cusip: &str, auction_date: &str) -> FiscalRow {
        row(&[
            ("record_date", record_date),
            ("security_type", "Bill"),
            ("security_term", "13-Week"),
            ("cusip", cusip),
            ("reopening", "No"),
            ("offering_amt", "null"),
            ("announcemt_date", "2026-09-10"),
            ("auction_date", auction_date),
            ("issue_date", "2026-09-17"),
        ])
    }

    #[test]
    fn empty_query_sends_no_filter() {
        assert_eq!(build_filters(&TreasuryAuctionQuery::new()).unwrap(), [None]);
    }

    #[test]
    fn query_fields_become_filter_clauses() {
        let query = TreasuryAuctionQuery::new()
            .security_types([TreasurySecurityType::Bill])
            .security_term("13-Week")
            .dates(Some("2026-01-01"), Some("2026-06-30"));
        assert_eq!(
            build_filters(&query).unwrap(),
            [Some(
                "security_type:eq:Bill,cash_management_bill_cmb:eq:No,security_term:eq:13-Week,\
                 auction_date:gte:2026-01-01,auction_date:lte:2026-06-30"
                    .to_string()
            )]
        );
    }

    #[test]
    fn each_security_type_gets_its_own_filter() {
        let query = TreasuryAuctionQuery::new()
            .security_types([
                TreasurySecurityType::CashManagementBill,
                TreasurySecurityType::Tips,
                TreasurySecurityType::Frn,
            ])
            .dates(Some("2026-01-01"), None);
        assert_eq!(
            build_filters(&query).unwrap(),
            [
                Some("cash_management_bill_cmb:eq:Yes,auction_date:gte:2026-01-01".to_string()),
                Some("inflation_index_security:eq:Yes,auction_date:gte:2026-01-01".to_string()),
                Some("floating_rate:eq:Yes,auction_date:gte:2026-01-01".to_string()),
            ]
        );
    }

    fn fixture_rows(json: &str) -> Vec<FiscalRow> {
        serde_json::from_str::<crate::adapters::fiscaldata::models::FiscalResponse>(json)
            .unwrap()
            .data
    }

    #[test]
    fn flag_columns_type_tips_frn_and_cash_management_bills() {
        let rows = fixture_rows(include_str!(
            "../../../../../../tests/fixtures/fiscaldata/auctions_query_classes.json"
        ));
        let types: Vec<_> = rows
            .iter()
            .map(|row| to_auction(row).unwrap().security_type)
            .collect();
        assert_eq!(
            types,
            [
                TreasurySecurityType::Tips,
                TreasurySecurityType::Frn,
                TreasurySecurityType::CashManagementBill,
                TreasurySecurityType::Bill,
            ]
        );
    }

    #[test]
    fn upcoming_tips_and_frn_spellings_are_typed() {
        let rows = fixture_rows(include_str!(
            "../../../../../../tests/fixtures/fiscaldata/upcoming_auctions_classes.json"
        ));
        let types: Vec<_> = rows
            .iter()
            .map(|row| to_upcoming(row).unwrap().security_type)
            .collect();
        assert_eq!(
            types,
            [
                TreasurySecurityType::Tips,
                TreasurySecurityType::Frn,
                TreasurySecurityType::CashManagementBill,
                TreasurySecurityType::Bond,
            ]
        );
    }

    #[test]
    fn filter_value_with_grammar_characters_is_rejected() {
        let query = TreasuryAuctionQuery::new().security_term("13-Week,Note");
        assert!(matches!(
            build_filters(&query),
            Err(FinanceError::InvalidParameter { .. })
        ));
    }

    #[tokio::test]
    async fn limit_outside_page_size_range_is_rejected() {
        for limit in [0, MAX_LIMIT + 1] {
            let query = TreasuryAuctionQuery::new().limit(limit);
            assert!(matches!(
                fetch_treasury_auctions_response(&query).await,
                Err(FinanceError::InvalidParameter { .. })
            ));
        }
    }

    #[test]
    fn malformed_date_is_rejected() {
        let query = TreasuryAuctionQuery::new().dates(Some("01/2025"), None);
        assert!(matches!(
            build_filters(&query),
            Err(FinanceError::InvalidParameter { .. })
        ));
    }

    #[test]
    fn bill_maps_discount_rate_and_leaves_yield_unset() {
        let auction = to_auction(&bill_row()).unwrap();
        assert_eq!(auction.cusip, "912797UK1");
        assert_eq!(auction.security_type, TreasurySecurityType::Bill);
        assert_eq!(auction.maturity_date.to_string(), "2026-10-15");
        assert_eq!(auction.reopening, Some(true));
        assert_eq!(auction.bid_to_cover_ratio, Some(2.85));
        assert_eq!(auction.high_discount_rate, Some(3.735));
        assert_eq!(auction.high_investment_rate, Some(3.803));
        assert_eq!(auction.high_yield, None);
        assert_eq!(auction.interest_rate, None);
        // Columns absent from the response, not merely null.
        assert_eq!(auction.competitive_accepted, None);
    }

    #[test]
    fn row_missing_an_identity_column_is_dropped() {
        let mut incomplete = bill_row();
        incomplete.remove("cusip");
        assert!(to_auction(&incomplete).is_none());
    }

    #[test]
    fn schedule_keeps_only_the_newest_record_date() {
        let rows = vec![
            schedule_row("2026-09-04", "912797VH7", "2026-09-14"),
            schedule_row("2026-09-04", "912797VL8", "2026-09-10"),
            schedule_row("2024-03-08", "912797JW8", "2024-03-14"),
        ];
        let schedule = newest_schedule(&rows, NaiveDate::from_ymd_opt(2026, 9, 1).unwrap());
        assert_eq!(schedule.len(), 2);
        assert_eq!(
            schedule
                .iter()
                .map(|a| a.auction_date.to_string())
                .collect::<Vec<_>>(),
            ["2026-09-10", "2026-09-14"]
        );
        assert_eq!(schedule[0].announcement_date.to_string(), "2026-09-10");
        assert_eq!(schedule[0].reopening, Some(false));
        assert_eq!(schedule[0].offering_amount, None);
    }

    #[test]
    fn schedule_of_no_rows_is_empty() {
        assert!(newest_schedule(&[], NaiveDate::from_ymd_opt(2026, 9, 1).unwrap()).is_empty());
    }

    #[test]
    fn schedule_drops_auctions_before_today() {
        let rows = fixture_rows(include_str!(
            "../../../../../../tests/fixtures/fiscaldata/upcoming_auctions.json"
        ));
        let dates = |today| {
            newest_schedule(&rows, today)
                .iter()
                .map(|a| a.auction_date.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            dates(NaiveDate::from_ymd_opt(2026, 10, 28).unwrap()),
            ["2026-10-28", "2026-10-29"]
        );
        assert!(dates(NaiveDate::from_ymd_opt(2026, 12, 15).unwrap()).is_empty());
    }

    #[tokio::test]
    async fn limit_and_filter_reach_the_wire() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/v1/accounting/od/auctions_query")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("page[size]".into(), "25".into()),
                mockito::Matcher::UrlEncoded("sort".into(), "-auction_date".into()),
                mockito::Matcher::UrlEncoded(
                    "filter".into(),
                    "security_type:eq:Bill,cash_management_bill_cmb:eq:No,\
                     auction_date:gte:2026-01-01"
                        .into(),
                ),
            ]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({ "data": [bill_row()], "meta": { "total-pages": 1 } })
                    .to_string(),
            )
            .create_async()
            .await;

        let query = TreasuryAuctionQuery::new()
            .security_types([TreasurySecurityType::Bill])
            .dates(Some("2026-01-01"), None)
            .limit(25);
        let (rows, _) = test_client(&server.url())
            .rows(
                &RowQuery {
                    dataset: AUCTIONS_DATASET,
                    fields: AUCTION_FIELDS,
                    sort: "-auction_date",
                    filter: build_filters(&query).unwrap()[0].as_deref(),
                    page_size: query.limit.unwrap(),
                },
                1,
            )
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
    }

    #[tokio::test]
    async fn paging_stops_at_the_page_cap() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/v1/accounting/od/auctions_query")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({ "data": [bill_row()], "meta": { "total-pages": 9 } })
                    .to_string(),
            )
            .expect(1)
            .create_async()
            .await;

        let (rows, _) = test_client(&server.url())
            .rows(
                &RowQuery {
                    dataset: AUCTIONS_DATASET,
                    fields: AUCTION_FIELDS,
                    sort: "-auction_date",
                    filter: None,
                    page_size: 100,
                },
                1,
            )
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
    }

    #[tokio::test]
    async fn no_matching_auctions_is_an_empty_list() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/v1/accounting/od/auctions_query")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(serde_json::json!({ "data": [], "meta": { "total-pages": 0 } }).to_string())
            .create_async()
            .await;

        let (rows, _) = test_client(&server.url())
            .rows(
                &RowQuery {
                    dataset: AUCTIONS_DATASET,
                    fields: AUCTION_FIELDS,
                    sort: "-auction_date",
                    filter: None,
                    page_size: 100,
                },
                1,
            )
            .await
            .unwrap();
        assert!(rows.iter().filter_map(to_auction).next().is_none());
    }

    #[tokio::test]
    async fn rejected_query_surfaces_the_api_message() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/v1/accounting/od/auctions_query")
            .match_query(mockito::Matcher::Any)
            .with_status(400)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "error": "Invalid Query Param",
                    "message": "Field 'nope' does not exist."
                })
                .to_string(),
            )
            .create_async()
            .await;

        let err = test_client(&server.url())
            .rows(
                &RowQuery {
                    dataset: AUCTIONS_DATASET,
                    fields: "nope",
                    sort: "-auction_date",
                    filter: None,
                    page_size: 100,
                },
                1,
            )
            .await
            .unwrap_err();
        match err {
            FinanceError::Provider {
                provider, context, ..
            } => {
                assert_eq!(provider, Provider::FiscalData);
                assert!(context.contains("does not exist"), "got {context}");
            }
            other => panic!("expected Provider error, got {other:?}"),
        }
    }
}

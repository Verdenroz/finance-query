//! US Treasury securities auctions, on the `ECONOMIC` capability, from
//! TreasuryDirect.

use finance_query_base::NaiveDate;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::init;
use finance_query_base::models::economic::{
    TreasuryAuction, TreasuryAuctionQuery, TreasurySecurityType, UpcomingAuction,
};
use finance_query_base::support::common::dates::parse_date;

use super::super::treasurydirect::{SecurityRow, TreasuryDirectClient};
use super::parse_value;

/// Auctions returned when the caller names no limit.
const DEFAULT_LIMIT: u32 = 100;

/// Ceiling on `limit`.
const MAX_LIMIT: u32 = 1_000;

/// `search` bounds the issue date, which trails the auction by up to 16 days.
const ISSUE_LAG: chrono::Days = chrono::Days::new(31);

/// The `search` parameters for one security class.
fn search_params(
    query: &TreasuryAuctionQuery,
    security_type: Option<TreasurySecurityType>,
) -> Result<Vec<(&'static str, String)>> {
    if let (Some(from), Some(to)) = (query.from, query.to)
        && from > to
    {
        return Err(FinanceError::invalid_parameter(
            "to",
            "must not be before `from`",
        ));
    }
    let mut params = Vec::new();
    match security_type {
        Some(TreasurySecurityType::Unknown) => {
            return Err(FinanceError::invalid_parameter(
                "security_type",
                "unrecognised security type",
            ));
        }
        Some(security_type) => params.push(("type", security_type.as_str().to_string())),
        None => {}
    }
    if let Some(security_term) = &query.security_term {
        // TreasuryDirect fails on a comma in a parameter value.
        if security_term.contains(',') {
            return Err(FinanceError::invalid_parameter(
                "security_term",
                format!("'{security_term}' may not contain ','"),
            ));
        }
        params.push(("securityTerm", security_term.clone()));
    }
    if let Some(from) = query.from {
        params.push(("startDate", from.to_string()));
    }
    if let Some(end) = query.to.and_then(|to| to.checked_add_days(ISSUE_LAG)) {
        params.push(("endDate", end.to_string()));
    }
    Ok(params)
}

fn text(row: &SecurityRow, field: &str) -> Option<String> {
    let raw = row.get(field)?.as_deref()?.trim();
    (!raw.is_empty()).then(|| raw.to_string())
}

fn date(row: &SecurityRow, field: &str) -> Option<NaiveDate> {
    parse_date(&text(row, field)?)
}

fn number(row: &SecurityRow, field: &str) -> Option<f64> {
    parse_value(&text(row, field)?)
}

/// Read one of the `"Yes"`/`"No"` columns.
fn flag(row: &SecurityRow, field: &str) -> Option<bool> {
    match text(row, field)?.as_str() {
        "Yes" => Some(true),
        "No" => Some(false),
        _ => None,
    }
}

/// `type` separates CMBs, TIPS and FRNs, which `securityType` files under
/// bills, notes and bonds.
fn security_type(row: &SecurityRow) -> Option<TreasurySecurityType> {
    text(row, "type")?.parse().ok()
}

/// The non-competitive awards, less the foreign official (FIMA) ones.
fn noncompetitive_accepted(row: &SecurityRow) -> Option<f64> {
    let subtotal = number(
        row,
        "subtotalNoncompetitiveParAwardedInsideOfOfferingAmount",
    )?;
    Some(subtotal - number(row, "fimaNoncompetitiveParAwarded").unwrap_or_default())
}

fn to_auction(row: &SecurityRow) -> Option<TreasuryAuction> {
    Some(init!(TreasuryAuction {
        cusip: text(row, "cusip")?,
        security_type: security_type(row)?,
        security_term: text(row, "securityTerm")?,
        auction_date: date(row, "competitiveAuctionCloseDate")?,
        issue_date: date(row, "issueDate")?,
        maturity_date: date(row, "maturityDate")?,
        reopening: flag(row, "reopening"),
        auction_format: text(row, "pricingMethod").map(|method| {
            if method.eq_ignore_ascii_case("Single-Price") {
                "Single-Price".to_string()
            } else {
                method
            }
        }),
        interest_rate: number(row, "interestRate"),
        offering_amount: number(row, "offeringAmount"),
        total_tendered: number(row, "grandTotalParRecognized"),
        total_accepted: number(row, "grandTotalParAwarded"),
        bid_to_cover_ratio: number(row, "bidToCoverRatio"),
        high_yield: number(row, "highYield"),
        high_discount_rate: number(row, "highRate"),
        high_investment_rate: number(row, "investmentRate"),
        high_price: number(row, "highPrice"),
        primary_dealer_accepted: number(row, "primaryDealersCompetitiveParAwarded"),
        direct_bidder_accepted: number(row, "directBiddersCompetitiveParAwarded"),
        indirect_bidder_accepted: number(row, "indirectBiddersCompetitiveParAwarded"),
        competitive_accepted: number(row, "subtotalCompetitiveParAwardedInsideOfOfferingAmount"),
        noncompetitive_accepted: noncompetitive_accepted(row),
        federal_reserve_accepted: number(row, "somaNoncompetitiveParAwarded"),
    }))
}

fn to_upcoming(row: &SecurityRow) -> Option<UpcomingAuction> {
    Some(init!(UpcomingAuction {
        security_type: security_type(row).unwrap_or_default(),
        security_term: text(row, "securityTerm").unwrap_or_default(),
        cusip: text(row, "cusip").unwrap_or_default(),
        reopening: flag(row, "reopening"),
        offering_amount: number(row, "offeringAmount"),
        announcement_date: date(row, "announcementDate")?,
        auction_date: date(row, "competitiveAuctionCloseDate")?,
        issue_date: date(row, "issueDate")?,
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
            format!("limit must be 1 to {MAX_LIMIT}, got {limit}"),
        ));
    }
    // `search` takes one `type`, so each class is its own request.
    let security_types: Vec<_> = if query.security_types.is_empty() {
        vec![None]
    } else {
        query.security_types.iter().copied().map(Some).collect()
    };
    let searches = security_types
        .into_iter()
        .map(|security_type| Ok((security_type, search_params(query, security_type)?)))
        .collect::<Result<Vec<_>>>()?;
    let client = super::super::treasurydirect()?;
    let found = futures::future::try_join_all(searches.iter().map(|(security_type, params)| {
        newest_matching(&client, query, *security_type, params, limit)
    }))
    .await?;

    let mut auctions: Vec<TreasuryAuction> = found.into_iter().flatten().collect();
    auctions.sort_by_key(|a| std::cmp::Reverse(a.auction_date));
    auctions.truncate(limit as usize);
    Ok(auctions)
}

/// Walk `search`, newest auction first, until `limit` rows match or it runs out.
async fn newest_matching(
    client: &TreasuryDirectClient,
    query: &TreasuryAuctionQuery,
    security_type: Option<TreasurySecurityType>,
    params: &[(&'static str, String)],
    limit: u32,
) -> Result<Vec<TreasuryAuction>> {
    let page_size = limit.max(DEFAULT_LIMIT);
    let mut auctions = Vec::new();
    for page in 0u32.. {
        let mut params = params.to_vec();
        params.push(("pagesize", page_size.to_string()));
        params.push(("pagenum", page.to_string()));
        let rows = client.securities("search", &params).await?;
        // `type=Bill` also returns CMBs, and the date bounds are on issue date.
        auctions.extend(rows.iter().filter_map(to_auction).filter(|a| {
            security_type.is_none_or(|t| a.security_type == t)
                && query.from.is_none_or(|from| a.auction_date >= from)
                && query.to.is_none_or(|to| a.auction_date <= to)
        }));
        if rows.len() < page_size as usize || auctions.len() >= limit as usize {
            break;
        }
    }
    Ok(auctions)
}

/// Fetch the auctions Treasury has scheduled on or after today in US Eastern
/// time, soonest first.
pub(crate) async fn fetch_upcoming_auctions_response() -> Result<Vec<UpcomingAuction>> {
    let rows = super::super::treasurydirect()?
        .securities("upcoming", &[])
        .await?;
    let today = chrono::Utc::now()
        .with_timezone(&chrono_tz::America::New_York)
        .date_naive();
    Ok(schedule(&rows, today))
}

/// The auctions held on or after `today`, soonest first.
fn schedule(rows: &[SecurityRow], today: NaiveDate) -> Vec<UpcomingAuction> {
    let mut upcoming: Vec<UpcomingAuction> = rows
        .iter()
        .filter_map(to_upcoming)
        .filter(|auction| auction.auction_date >= today)
        .collect();
    upcoming.sort_by_key(|a| a.auction_date);
    upcoming
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(json: &str) -> Vec<SecurityRow> {
        serde_json::from_str(json).unwrap()
    }

    fn day(value: &str) -> NaiveDate {
        value.parse().unwrap()
    }

    fn held() -> Vec<SecurityRow> {
        rows(include_str!(
            "../../../../../../tests/fixtures/fiscaldata/treasurydirect_auctioned.json"
        ))
    }

    fn announced() -> Vec<SecurityRow> {
        rows(include_str!(
            "../../../../../../tests/fixtures/fiscaldata/treasurydirect_upcoming.json"
        ))
    }

    #[test]
    fn bill_result_maps_every_figure() {
        let auction = to_auction(&held()[0]).unwrap();
        assert_eq!(auction.cusip, "912797WR4");
        assert_eq!(auction.security_type, TreasurySecurityType::Bill);
        assert_eq!(auction.security_term, "4-Week");
        assert_eq!(auction.auction_date, day("2026-12-24"));
        assert_eq!(auction.issue_date, day("2026-12-29"));
        assert_eq!(auction.maturity_date, day("2027-01-26"));
        assert_eq!(auction.reopening, Some(true));
        assert_eq!(auction.auction_format.as_deref(), Some("Single-Price"));
        assert_eq!(auction.interest_rate, None);
        assert_eq!(auction.offering_amount, Some(90_000_000_000.0));
        assert_eq!(auction.total_tendered, Some(266_917_757_400.0));
        assert_eq!(auction.total_accepted, Some(96_871_217_400.0));
        assert_eq!(auction.bid_to_cover_ratio, Some(2.89));
        assert_eq!(auction.high_yield, None);
        assert_eq!(auction.high_discount_rate, Some(4.165));
        assert_eq!(auction.high_investment_rate, Some(4.237));
        assert_eq!(auction.high_price, Some(99.676056));
        assert_eq!(auction.primary_dealer_accepted, Some(22_953_200_000.0));
        assert_eq!(auction.direct_bidder_accepted, Some(4_000_000_000.0));
        assert_eq!(auction.indirect_bidder_accepted, Some(55_672_329_000.0));
        assert_eq!(auction.competitive_accepted, Some(82_625_529_000.0));
        assert_eq!(auction.noncompetitive_accepted, Some(5_374_668_400.0));
        assert_eq!(auction.federal_reserve_accepted, Some(6_871_020_000.0));
    }

    #[test]
    fn type_separates_tips_and_frns_from_notes() {
        let types: Vec<_> = held()
            .iter()
            .map(|row| to_auction(row).unwrap().security_type)
            .collect();
        assert_eq!(
            types,
            [
                TreasurySecurityType::Bill,
                TreasurySecurityType::Note,
                TreasurySecurityType::Bond,
                TreasurySecurityType::Tips,
                TreasurySecurityType::Frn,
            ]
        );
    }

    #[test]
    fn schedule_keeps_every_announced_auction_from_today() {
        let schedule = schedule(&announced(), day("2026-12-29"));
        assert_eq!(schedule.len(), 8);
        assert!(schedule.iter().all(|a| a.auction_date >= day("2026-12-29")));
        assert!(
            schedule
                .windows(2)
                .all(|w| w[0].auction_date <= w[1].auction_date)
        );
    }

    #[test]
    fn unannounced_fields_do_not_drop_an_upcoming_auction() {
        let mut row = announced().remove(0);
        row.insert("cusip".into(), Some(String::new()));
        row.insert("offeringAmount".into(), None);
        let upcoming = to_upcoming(&row).unwrap();
        assert_eq!(upcoming.cusip, "");
        assert_eq!(upcoming.offering_amount, None);
    }

    #[test]
    fn query_becomes_search_parameters() {
        let query = TreasuryAuctionQuery::new()
            .security_term("13-Week")
            .from(day("2026-01-01"))
            .to(day("2026-06-30"));
        assert_eq!(
            search_params(&query, Some(TreasurySecurityType::CashManagementBill)).unwrap(),
            [
                ("type", "CMB".to_string()),
                ("securityTerm", "13-Week".to_string()),
                ("startDate", "2026-01-01".to_string()),
                ("endDate", "2026-07-31".to_string()),
            ]
        );
    }

    #[test]
    fn a_term_list_is_rejected() {
        let query = TreasuryAuctionQuery::new().security_term("13-Week,26-Week");
        assert!(matches!(
            search_params(&query, None),
            Err(FinanceError::InvalidParameter { .. })
        ));
    }

    #[test]
    fn a_reversed_range_is_rejected() {
        let query = TreasuryAuctionQuery::new()
            .from(day("2024-02-01"))
            .to(day("2024-01-01"));
        assert!(matches!(
            search_params(&query, None),
            Err(FinanceError::InvalidParameter { param, .. }) if param == "to"
        ));
    }

    #[tokio::test]
    async fn limit_outside_range_is_rejected() {
        for limit in [0, MAX_LIMIT + 1] {
            let query = TreasuryAuctionQuery::new().limit(limit);
            assert!(matches!(
                fetch_treasury_auctions_response(&query).await,
                Err(FinanceError::InvalidParameter { .. })
            ));
        }
    }

    #[tokio::test]
    async fn pages_until_enough_rows_of_the_asked_class() {
        let mut server = mockito::Server::new_async().await;
        let bill = held().remove(0);
        let mut cmb = bill.clone();
        cmb.insert("type".into(), Some("CMB".into()));
        let mut mocks = Vec::new();
        for (number, rows) in [("0", vec![cmb; 100]), ("1", vec![bill])] {
            mocks.push(
                server
                    .mock("GET", "/search")
                    .match_query(mockito::Matcher::AllOf(vec![
                        mockito::Matcher::UrlEncoded("type".into(), "Bill".into()),
                        mockito::Matcher::UrlEncoded("pagenum".into(), number.into()),
                    ]))
                    .with_body(serde_json::to_string(&rows).unwrap())
                    .create_async()
                    .await,
            );
        }
        let client = TreasuryDirectClient::new(
            std::time::Duration::from_secs(5),
            std::sync::Arc::new(finance_query_base::support::rate_limiter::RateLimiter::new(
                100.0,
            )),
            server.url(),
        )
        .unwrap();

        let query = TreasuryAuctionQuery::new();
        let bill_type = Some(TreasurySecurityType::Bill);
        let params = search_params(&query, bill_type).unwrap();
        let auctions = newest_matching(&client, &query, bill_type, &params, 1)
            .await
            .unwrap();

        assert_eq!(auctions.len(), 1);
        for mock in mocks {
            mock.assert_async().await;
        }
    }
}

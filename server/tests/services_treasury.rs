use finance_query::{Capability, Provider, Providers, TreasuryAuctionQuery, TreasurySecurityType};
use finance_query_server::cache::Cache;
use finance_query_server::services::treasury;
use mockito::{Matcher, Server};
use serde_json::json;
use std::sync::Arc;

const AUCTIONS: &str = "/TA_WS/securities/search";
const UPCOMING: &str = "/TA_WS/securities/upcoming";

// One test: the FiscalData endpoint override is process-global, so cases share a single server.
#[tokio::test]
async fn treasury_services_shape_treasurydirect_responses_and_map_errors() {
    let mut server = Server::new_async().await;
    let auctions = server
        .mock("GET", AUCTIONS)
        .match_query(Matcher::Any)
        .with_body(
            json!([{
                "cusip": "912797UK1", "type": "Bill", "securityTerm": "13-Week",
                "competitiveAuctionCloseDate": "2026-09-01T00:00:00",
                "issueDate": "2026-09-04T00:00:00", "maturityDate": "2026-12-03T00:00:00",
                "reopening": "No", "interestRate": "", "highYield": "4.125",
                "bidToCoverRatio": "2.9", "offeringAmount": "70000000000"
            }])
            .to_string(),
        )
        .create_async()
        .await;
    let upcoming = server
        .mock("GET", UPCOMING)
        .match_query(Matcher::Any)
        .with_body(
            json!([
                {"type": "Note", "securityTerm": "10-Year", "reopening": "Yes",
                 "cusip": "91282CNN7", "offeringAmount": "39000000000",
                 "announcementDate": "2099-09-08T00:00:00",
                 "competitiveAuctionCloseDate": "2099-09-10T00:00:00",
                 "issueDate": "2099-09-15T00:00:00"},
                {"type": "Bill", "securityTerm": "4-Week", "reopening": "No",
                 "cusip": "912797UL9", "offeringAmount": "80000000000",
                 "announcementDate": "2099-09-02T00:00:00",
                 "competitiveAuctionCloseDate": "2099-09-04T00:00:00",
                 "issueDate": "2099-09-09T00:00:00"}
            ])
            .to_string(),
        )
        .create_async()
        .await;

    let providers = Arc::new(
        Providers::builder()
            .providers([Provider::FiscalData])
            .endpoint(Provider::FiscalData, server.url())
            .route(Capability::ECONOMIC, [Provider::FiscalData])
            .build()
            .await
            .unwrap(),
    );
    let cache = Cache::new(None).await;

    let value = treasury::get_treasury_auctions(&cache, &providers, TreasuryAuctionQuery::new())
        .await
        .unwrap();
    let rows = value.as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["cusip"], "912797UK1");
    assert_eq!(rows[0]["highYield"], 4.125);
    assert!(rows[0]["interestRate"].is_null());
    auctions.assert_async().await;

    let value = treasury::get_upcoming_auctions(&cache, &providers)
        .await
        .unwrap();
    let rows = value.as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0]["securityTerm"], "4-Week",
        "soonest auction comes first"
    );
    upcoming.assert_async().await;

    server.reset();
    let failing = server
        .mock("GET", AUCTIONS)
        .match_query(Matcher::Any)
        .with_status(500)
        .create_async()
        .await;
    let query = TreasuryAuctionQuery::new().security_types([TreasurySecurityType::Note]);
    let err = treasury::get_treasury_auctions(&cache, &providers, query)
        .await
        .unwrap_err();
    assert!(!err.to_string().is_empty());
    failing.assert_async().await;
}

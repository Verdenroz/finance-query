use finance_query::{Capability, FilingSectionForm, FinanceError, Provider, Providers, edgar};
use mockito::{Server, ServerGuard};
use serde_json::json;

async fn providers(server: &ServerGuard) -> Providers {
    let _ = edgar::init("it@example.com");
    Providers::builder()
        .providers([Provider::Edgar])
        .endpoint(Provider::Edgar, server.url())
        .route(Capability::FILINGS, [Provider::Edgar])
        .route(Capability::CORPORATE, [Provider::Edgar])
        .build()
        .await
        .unwrap()
}

#[tokio::test]
async fn edgar_endpoint_reaches_the_client_without_a_key() {
    let mut server = Server::new_async().await;
    let tickers = server
        .mock("GET", "/files/company_tickers.json")
        .with_body(r#"{"0":{"cik_str":320193,"ticker":"AAPL","title":"Apple Inc."}}"#)
        .create_async()
        .await;
    let submissions = server
        .mock("GET", "/submissions/CIK0000320193.json")
        .with_body(
            json!({
                "cik": "0000320193", "name": "Apple Inc.",
                "filings": {"recent": {
                    "accessionNumber": ["0000320193-24-000123"],
                    "filingDate": ["2024-11-01"], "form": ["10-K"],
                    "primaryDocument": ["aapl-20240928.htm"]
                }}
            })
            .to_string(),
        )
        .create_async()
        .await;
    let providers = providers(&server).await;

    let filings = providers.filings("AAPL").get().await.unwrap();

    assert_eq!(filings.filings.len(), 1);
    assert_eq!(
        filings.filings[0].company_name.as_deref(),
        Some("Apple Inc.")
    );
    assert_eq!(
        filings.filings[0].filing_url.as_deref(),
        Some("https://www.sec.gov/Archives/edgar/data/320193/000032019324000123/aapl-20240928.htm")
    );
    tickers.assert_async().await;
    submissions.assert_async().await;
}

#[tokio::test]
async fn edgar_endpoint_fails_closed_on_a_host_it_cannot_rewrite() {
    let server = Server::new_async().await;
    let providers = providers(&server).await;

    let result = providers
        .scope(edgar::archive("https://xbrl.sec.gov/dei/2026/dei-2026.xsd"))
        .await;

    assert!(matches!(result, Err(FinanceError::InvalidParameter { .. })));
}

#[tokio::test]
async fn edgar_cik_map_does_not_leak_between_origins() {
    let mut first = Server::new_async().await;
    first
        .mock("GET", "/files/company_tickers.json")
        .with_body(r#"{"0":{"cik_str":42,"ticker":"MOCK","title":"Mock Inc."}}"#)
        .create_async()
        .await;
    let mut second = Server::new_async().await;
    second
        .mock("GET", "/files/company_tickers.json")
        .with_body(r#"{"0":{"cik_str":7,"ticker":"OTHER","title":"Other Inc."}}"#)
        .create_async()
        .await;
    let first = providers(&first).await;
    let second = providers(&second).await;

    assert_eq!(first.scope(edgar::resolve_cik("MOCK")).await.unwrap(), 42);
    let leaked = second.scope(edgar::resolve_cik("MOCK")).await;

    assert!(matches!(leaked, Err(FinanceError::SymbolNotFound { .. })));
}

async fn mock_filer(server: &mut ServerGuard, form: &str, accessions: &[&str]) {
    server
        .mock("GET", "/files/company_tickers.json")
        .with_body(r#"{"0":{"cik_str":320193,"ticker":"AAPL","title":"Apple Inc."}}"#)
        .create_async()
        .await;
    server
        .mock("GET", "/submissions/CIK0000320193.json")
        .with_body(
            json!({
                "cik": "0000320193",
                "filings": {"recent": {
                    "accessionNumber": accessions,
                    "form": vec![form; accessions.len()],
                    "primaryDocument": vec!["doc.xml"; accessions.len()]
                }}
            })
            .to_string(),
        )
        .create_async()
        .await;
}

async fn mock_form4(server: &mut ServerGuard, folder: &str) {
    server
        .mock("GET", format!("{folder}/index.json").as_str())
        .with_body(r#"{"directory":{"item":[{"name":"form4.xml"}]}}"#)
        .create_async()
        .await;
    server
        .mock("GET", format!("{folder}/form4.xml").as_str())
        .with_body(
            r#"<ownershipDocument><documentType>4</documentType>
            <nonDerivativeTable><nonDerivativeTransaction>
            <securityTitle><value>Common Stock</value></securityTitle>
            </nonDerivativeTransaction></nonDerivativeTable></ownershipDocument>"#,
        )
        .create_async()
        .await;
}

#[tokio::test]
async fn edgar_insider_trades_read_the_index_under_the_issuer() {
    let mut server = Server::new_async().await;
    mock_filer(&mut server, "4", &["0001127602-24-000123"]).await;
    mock_form4(
        &mut server,
        "/Archives/edgar/data/320193/000112760224000123",
    )
    .await;
    let providers = providers(&server).await;

    let trades = providers.filings("AAPL").insider_trades(1).await.unwrap();

    assert_eq!(trades.len(), 1);
}

#[tokio::test]
async fn edgar_insider_trades_skip_a_missing_filing() {
    let mut server = Server::new_async().await;
    mock_filer(
        &mut server,
        "4",
        &["0000320193-24-000001", "0000320193-24-000002"],
    )
    .await;
    server
        .mock(
            "GET",
            "/Archives/edgar/data/320193/000032019324000001/index.json",
        )
        .with_status(404)
        .create_async()
        .await;
    mock_form4(
        &mut server,
        "/Archives/edgar/data/320193/000032019324000002",
    )
    .await;
    let providers = providers(&server).await;

    let trades = providers.filings("AAPL").insider_trades(2).await.unwrap();

    assert_eq!(trades.len(), 1);
}

#[tokio::test]
async fn edgar_insider_trades_fail_when_every_filing_is_missing() {
    let mut server = Server::new_async().await;
    mock_filer(&mut server, "4", &["0000320193-24-000123"]).await;
    server
        .mock(
            "GET",
            "/Archives/edgar/data/320193/000032019324000123/index.json",
        )
        .with_status(404)
        .create_async()
        .await;
    let providers = providers(&server).await;

    let result = providers.filings("AAPL").insider_trades(1).await;

    assert!(
        matches!(result, Err(FinanceError::Provider { .. })),
        "{result:?}"
    );
}

#[tokio::test]
async fn edgar_insider_trades_stop_on_a_rate_block() {
    let mut server = Server::new_async().await;
    mock_filer(
        &mut server,
        "4",
        &["0000320193-24-000001", "0000320193-24-000002"],
    )
    .await;
    server
        .mock(
            "GET",
            "/Archives/edgar/data/320193/000032019324000001/index.json",
        )
        .with_status(403)
        .with_body(include_str!("../fixtures/edgar/rate_limited.html"))
        .create_async()
        .await;
    mock_form4(
        &mut server,
        "/Archives/edgar/data/320193/000032019324000002",
    )
    .await;
    let providers = providers(&server).await;

    let result = providers.filings("AAPL").insider_trades(2).await;

    assert!(
        matches!(result, Err(FinanceError::RateLimited { .. })),
        "{result:?}"
    );
}

#[tokio::test]
async fn edgar_risk_factors_fail_without_a_10k() {
    let mut server = Server::new_async().await;
    mock_filer(&mut server, "8-K", &["0000320193-24-000123"]).await;
    let providers = providers(&server).await;

    let result = providers.filings("AAPL").risk_factors().await;

    assert!(
        matches!(result, Err(FinanceError::SymbolNotFound { .. })),
        "{result:?}"
    );
}

#[tokio::test]
async fn edgar_institutional_holdings_read_the_index_under_the_manager() {
    let mut server = Server::new_async().await;
    mock_filer(&mut server, "13F-HR", &["0000950123-24-000001"]).await;
    server
        .mock(
            "GET",
            "/Archives/edgar/data/950123/000095012324000001/index.json",
        )
        .with_status(404)
        .create_async()
        .await;
    let folder = "/Archives/edgar/data/320193/000095012324000001";
    server
        .mock("GET", format!("{folder}/index.json").as_str())
        .with_body(r#"{"directory":{"item":[{"name":"infotable.xml"}]}}"#)
        .create_async()
        .await;
    server
        .mock("GET", format!("{folder}/infotable.xml").as_str())
        .with_body(
            "<informationTable><infoTable><nameOfIssuer>APPLE INC</nameOfIssuer>\
             </infoTable></informationTable>",
        )
        .create_async()
        .await;
    let providers = providers(&server).await;

    let holdings = providers
        .filings("AAPL")
        .institutional_holdings()
        .await
        .unwrap();

    assert_eq!(holdings.len(), 1);
}

#[tokio::test]
async fn edgar_risk_factors_read_the_10k_under_the_registrant() {
    let mut server = Server::new_async().await;
    mock_filer(&mut server, "10-K", &["0001193125-24-000001"]).await;
    server
        .mock(
            "GET",
            "/Archives/edgar/data/1193125/000119312524000001/doc.xml",
        )
        .with_status(404)
        .create_async()
        .await;
    server
        .mock(
            "GET",
            "/Archives/edgar/data/320193/000119312524000001/doc.xml",
        )
        .with_body(
            "<p>Item 1A. Risk Factors</p><p>Competition is intense.</p>\
             <p>Item 1B. Unresolved Staff Comments</p>",
        )
        .create_async()
        .await;
    let providers = providers(&server).await;

    let factors = providers.filings("AAPL").risk_factors().await.unwrap();

    assert!(!factors.is_empty());
}

#[tokio::test]
async fn edgar_filing_sections_read_the_index_under_the_registrant() {
    let mut server = Server::new_async().await;
    mock_filer(&mut server, "10-K", &["0001193125-24-000001"]).await;
    server
        .mock(
            "GET",
            "/Archives/edgar/data/1193125/000119312524000001/index.json",
        )
        .with_status(404)
        .create_async()
        .await;
    let folder = "/Archives/edgar/data/320193/000119312524000001";
    server
        .mock("GET", format!("{folder}/index.json").as_str())
        .with_body(r#"{"directory":{"item":[{"name":"aapl-10k.htm","size":"10"}]}}"#)
        .create_async()
        .await;
    server
        .mock("GET", format!("{folder}/aapl-10k.htm").as_str())
        .with_body("<p>Item 1A. Risk Factors</p><p>Competition is intense.</p>")
        .create_async()
        .await;
    let providers = providers(&server).await;

    let sections = providers
        .filings("AAPL")
        .sections("0001193125-24-000001", FilingSectionForm::TenK)
        .await
        .unwrap();

    assert!(!sections.is_empty());
}

async fn mock_exhibit(server: &mut ServerGuard, folder: &str) {
    server
        .mock("GET", format!("{folder}/index.json").as_str())
        .with_body(r#"{"directory":{"item":[{"name":"ex99_1.htm"}]}}"#)
        .create_async()
        .await;
    server
        .mock("GET", format!("{folder}/ex99_1.htm").as_str())
        .with_body("<p>Apple reports fourth quarter results</p>")
        .create_async()
        .await;
}

async fn press_releases(
    server: &ServerGuard,
    limit: u32,
) -> finance_query::Result<Vec<finance_query::PressRelease>> {
    let providers = providers(server).await;
    let ticker = providers.ticker("AAPL").build().await.unwrap();
    ticker.press_releases(limit).await
}

#[tokio::test]
async fn edgar_press_releases_read_the_exhibit_under_the_registrant() {
    let mut server = Server::new_async().await;
    mock_filer(&mut server, "8-K", &["0001193125-24-000001"]).await;
    server
        .mock(
            "GET",
            "/Archives/edgar/data/1193125/000119312524000001/index.json",
        )
        .with_status(404)
        .create_async()
        .await;
    mock_exhibit(
        &mut server,
        "/Archives/edgar/data/320193/000119312524000001",
    )
    .await;

    let releases = press_releases(&server, 1).await.unwrap();

    assert_eq!(releases.len(), 1);
}

#[tokio::test]
async fn edgar_press_releases_skip_a_missing_filing() {
    let mut server = Server::new_async().await;
    mock_filer(
        &mut server,
        "8-K",
        &["0000320193-24-000001", "0000320193-24-000002"],
    )
    .await;
    server
        .mock(
            "GET",
            "/Archives/edgar/data/320193/000032019324000001/index.json",
        )
        .with_status(404)
        .create_async()
        .await;
    mock_exhibit(
        &mut server,
        "/Archives/edgar/data/320193/000032019324000002",
    )
    .await;

    let releases = press_releases(&server, 2).await.unwrap();

    assert_eq!(releases.len(), 1);
}

#[tokio::test]
async fn edgar_press_releases_fail_when_every_filing_is_missing() {
    let mut server = Server::new_async().await;
    mock_filer(&mut server, "8-K", &["0000320193-24-000001"]).await;
    server
        .mock(
            "GET",
            "/Archives/edgar/data/320193/000032019324000001/index.json",
        )
        .with_status(404)
        .create_async()
        .await;

    let result = press_releases(&server, 1).await;

    assert!(
        matches!(result, Err(FinanceError::Provider { .. })),
        "{result:?}"
    );
}

#[tokio::test]
async fn edgar_press_releases_stop_on_a_rate_block() {
    let mut server = Server::new_async().await;
    mock_filer(
        &mut server,
        "8-K",
        &["0000320193-24-000001", "0000320193-24-000002"],
    )
    .await;
    server
        .mock(
            "GET",
            "/Archives/edgar/data/320193/000032019324000001/index.json",
        )
        .with_status(403)
        .with_body(include_str!("../fixtures/edgar/rate_limited.html"))
        .create_async()
        .await;
    mock_exhibit(
        &mut server,
        "/Archives/edgar/data/320193/000032019324000002",
    )
    .await;

    let result = press_releases(&server, 2).await;

    assert!(
        matches!(result, Err(FinanceError::RateLimited { .. })),
        "{result:?}"
    );
}

#[tokio::test]
async fn edgar_filing_sections_fall_back_to_the_accession_filer() {
    let mut server = Server::new_async().await;
    mock_filer(&mut server, "10-K", &["0000320193-24-000001"]).await;
    server
        .mock(
            "GET",
            "/Archives/edgar/data/320193/000078901924000001/index.json",
        )
        .with_status(404)
        .create_async()
        .await;
    let folder = "/Archives/edgar/data/789019/000078901924000001";
    server
        .mock("GET", format!("{folder}/index.json").as_str())
        .with_body(r#"{"directory":{"item":[{"name":"msft-10k.htm","size":"10"}]}}"#)
        .create_async()
        .await;
    server
        .mock("GET", format!("{folder}/msft-10k.htm").as_str())
        .with_body("<p>Item 1A. Risk Factors</p><p>Competition is intense.</p>")
        .create_async()
        .await;
    let providers = providers(&server).await;

    let sections = providers
        .filings("AAPL")
        .sections("0000789019-24-000001", FilingSectionForm::TenK)
        .await
        .unwrap();

    assert!(!sections.is_empty());
}

#[tokio::test]
async fn edgar_filing_index_under_reads_the_named_cik() {
    let mut server = Server::new_async().await;
    server
        .mock(
            "GET",
            "/Archives/edgar/data/1193125/000119312524000001/index.json",
        )
        .with_status(404)
        .create_async()
        .await;
    server
        .mock(
            "GET",
            "/Archives/edgar/data/320193/000119312524000001/index.json",
        )
        .with_body(r#"{"directory":{"item":[{"name":"aapl-10k.htm"}]}}"#)
        .create_async()
        .await;
    let providers = providers(&server).await;

    let index = providers
        .scope(edgar::filing_index_under(320193, "0001193125-24-000001"))
        .await
        .unwrap();
    let agent = providers
        .scope(edgar::filing_index("0001193125-24-000001"))
        .await;

    assert_eq!(index.directory.item.len(), 1);
    assert!(
        matches!(agent, Err(FinanceError::SymbolNotFound { .. })),
        "{agent:?}"
    );
}

#[tokio::test]
async fn edgar_filing_sections_need_no_ticker_lookup_for_a_self_filed_accession() {
    let mut server = Server::new_async().await;
    let tickers = server
        .mock("GET", "/files/company_tickers.json")
        .expect(0)
        .create_async()
        .await;
    let folder = "/Archives/edgar/data/789019/000078901924000001";
    server
        .mock("GET", format!("{folder}/index.json").as_str())
        .with_body(r#"{"directory":{"item":[{"name":"msft-10k.htm","size":"10"}]}}"#)
        .create_async()
        .await;
    server
        .mock("GET", format!("{folder}/msft-10k.htm").as_str())
        .with_body("<p>Item 1A. Risk Factors</p><p>Competition is intense.</p>")
        .create_async()
        .await;
    let providers = providers(&server).await;

    let sections = providers
        .filings("DELISTED")
        .sections("0000789019-24-000001", FilingSectionForm::TenK)
        .await
        .unwrap();

    assert!(!sections.is_empty());
    tickers.assert_async().await;
}

#[tokio::test]
async fn edgar_filing_sections_report_the_accession_folder_when_both_are_missing() {
    let mut server = Server::new_async().await;
    mock_filer(&mut server, "10-K", &["0001193125-24-000001"]).await;
    for cik in ["1193125", "320193"] {
        server
            .mock(
                "GET",
                format!("/Archives/edgar/data/{cik}/000119312524000001/index.json").as_str(),
            )
            .with_status(404)
            .create_async()
            .await;
    }
    let providers = providers(&server).await;

    let result = providers
        .filings("AAPL")
        .sections("0001193125-24-000001", FilingSectionForm::TenK)
        .await;

    assert!(
        matches!(
            &result,
            Err(FinanceError::SymbolNotFound { context, .. })
                if context.contains("/data/1193125/")
        ),
        "{result:?}"
    );
}

#[tokio::test]
async fn edgar_ticker_reads_the_configured_endpoint() {
    let mut server = Server::new_async().await;
    mock_filer(&mut server, "10-K", &["0000320193-24-000001"]).await;
    let facts = server
        .mock("GET", "/api/xbrl/companyfacts/CIK0000320193.json")
        .with_body(r#"{"cik":320193,"entityName":"Mock Facts","facts":{}}"#)
        .create_async()
        .await;
    let providers = providers(&server).await;
    let ticker = providers.ticker("AAPL").build().await.unwrap();

    let submissions = ticker.edgar_submissions().await;
    let company = ticker.edgar_company_facts().await;

    assert_eq!(
        submissions.unwrap().cik,
        Some(320193),
        "submissions did not read the mock"
    );
    assert_eq!(company.unwrap().entity_name.as_deref(), Some("Mock Facts"));
    facts.assert_async().await;
}

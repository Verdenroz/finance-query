//! Wire contract for the typed REST *query* and *body* parameters.
//!
//! `format` moved from `Option<String>` to `Option<ValueFormat>` so the generated
//! spec regains its `raw | pretty | both` constraint; these pin the spellings it
//! accepts and that anything else is a 400. The rest cover enum spellings that an
//! earlier `String` → enum refactor silently dropped (`60m`, `1wk`, `q`, `asc`).

mod common;

use axum::http::StatusCode;
use axum::routing::post;
use axum::{Json, Router};
use finance_query::{
    FiscalQuarter, Frequency, IndicesRegion, Interval, Region, StatementType, TimeRange,
    ValueFormat,
};
use finance_query_server::params::{
    BatchFinancialsQuery, ChartQuery, CryptoCoinQuery, CryptoCoinsQuery, CustomScreenerRequest,
    EarningsTranscriptV2Query, EdgarSearchQuery, FeedsQuery, HoursQuery, IndicesQuery, LookupQuery,
    MarketSummaryQuery, QuoteQuery, QuotesQuery, ScreenersQuery, SearchQuery, SectorQuery,
    TrendingQuery,
};
use finance_query_server::rejections::json_rejections;

use common::{from_query, get_status, post_status, query_route};

// -- format ----------------------------------------------------------------

#[tokio::test]
async fn format_accepts_every_spelling_it_accepted_as_a_string() {
    // `parse_format` went through `ValueFormat::from_str`: case-insensitive,
    // with `fmt`/`full` aliases. All of it must survive the typing.
    for (spelling, want) in [
        ("raw", ValueFormat::Raw),
        ("pretty", ValueFormat::Pretty),
        ("both", ValueFormat::Both),
        ("fmt", ValueFormat::Pretty),
        ("full", ValueFormat::Both),
        ("RAW", ValueFormat::Raw),
        ("Pretty", ValueFormat::Pretty),
        ("BOTH", ValueFormat::Both),
        ("FMT", ValueFormat::Pretty),
        ("Full", ValueFormat::Both),
    ] {
        let q: QuoteQuery = from_query(&format!("format={spelling}"))
            .await
            .unwrap_or_else(|e| panic!("format={spelling}: {e}"));
        assert_eq!(q.format, Some(want), "format={spelling}");
    }
}

#[tokio::test]
async fn an_unrecognized_format_is_a_400_naming_the_parameter_and_spellings() {
    let app = query_route::<QuoteQuery>("/v2/quote/{symbol}")
        .layer(axum::middleware::from_fn(json_rejections));
    let (status, body) = get_status(app, "/v2/quote/AAPL?format=bogus").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let json: serde_json::Value = serde_json::from_str(&body).expect("json envelope");
    assert_eq!(json["status"], 400);
    let message = json["error"].as_str().expect("error string");
    assert!(message.contains("format"), "{message}");
    assert!(message.contains("raw, pretty or both"), "{message}");
}

#[tokio::test]
async fn an_empty_format_is_the_default() {
    let q: QuoteQuery = from_query("format=").await.expect("empty format is absent");
    assert_eq!(q.format, None);
}

#[tokio::test]
async fn an_omitted_format_is_absent_rather_than_an_error() {
    let q: QuoteQuery = from_query("").await.expect("format is optional");
    assert_eq!(q.format, None);
}

#[tokio::test]
async fn format_is_typed_on_every_struct_that_carries_it() {
    // One case per params struct declaring `format`, so a revert to `String`
    // fails here rather than silently shrinking the generated spec.
    let q: QuoteQuery = from_query("format=pretty").await.expect("QuoteQuery");
    assert_eq!(q.format, Some(ValueFormat::Pretty));
    let q: QuotesQuery = from_query("symbols=AAPL&format=pretty")
        .await
        .expect("QuotesQuery");
    assert_eq!(q.format, Some(ValueFormat::Pretty));
    let q: IndicesQuery = from_query("format=pretty").await.expect("IndicesQuery");
    assert_eq!(q.format, Some(ValueFormat::Pretty));
    let q: MarketSummaryQuery = from_query("format=pretty")
        .await
        .expect("MarketSummaryQuery");
    assert_eq!(q.format, Some(ValueFormat::Pretty));
    let q: ScreenersQuery = from_query("format=pretty").await.expect("ScreenersQuery");
    assert_eq!(q.format, Some(ValueFormat::Pretty));
    let q: SectorQuery = from_query("format=pretty").await.expect("SectorQuery");
    assert_eq!(q.format, Some(ValueFormat::Pretty));
}

// -- interval / range ------------------------------------------------------

#[tokio::test]
async fn sixty_m_is_still_accepted_as_an_hourly_interval() {
    let hour: ChartQuery = from_query("interval=1h").await.expect("interval=1h");
    let sixty: ChartQuery = from_query("interval=60m").await.expect("interval=60m");
    assert_eq!(sixty.interval, Interval::OneHour);
    assert_eq!(sixty.interval, hour.interval, "60m behaves exactly like 1h");
    assert_eq!(sixty.range, hour.range);
}

#[tokio::test]
async fn sixty_m_reaches_the_handler_through_the_real_extractor() {
    let (status, _) = get_status(
        query_route::<ChartQuery>("/v2/chart/{symbol}"),
        "/v2/chart/AAPL?interval=60m",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn one_wk_is_still_accepted_as_a_five_day_range() {
    let wk: ChartQuery = from_query("range=1wk").await.expect("range=1wk");
    assert_eq!(wk.range, TimeRange::FiveDays);
}

#[tokio::test]
async fn an_unknown_interval_is_still_a_400() {
    let (status, _) = get_status(
        query_route::<ChartQuery>("/v2/chart/{symbol}"),
        "/v2/chart/AAPL?interval=7y",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

// -- frequency / statement -------------------------------------------------

#[tokio::test]
async fn frequency_shorthands_the_old_parser_took_are_still_accepted() {
    for (spelling, want) in [
        ("annual", Frequency::Annual),
        ("yearly", Frequency::Annual),
        ("year", Frequency::Annual),
        ("quarterly", Frequency::Quarterly),
        ("quarter", Frequency::Quarterly),
        ("q", Frequency::Quarterly),
    ] {
        let q: BatchFinancialsQuery = from_query(&format!(
            "symbols=AAPL&statement=income&frequency={spelling}"
        ))
        .await
        .unwrap_or_else(|e| panic!("frequency={spelling}: {e}"));
        assert_eq!(q.frequency, want, "frequency={spelling}");
    }
}

#[tokio::test]
async fn the_statement_query_param_takes_the_same_spellings_as_the_path_one() {
    for (spelling, want) in [
        ("income", StatementType::Income),
        ("income-statement", StatementType::Income),
        ("balance", StatementType::Balance),
        ("balance-sheet", StatementType::Balance),
        ("cashflow", StatementType::CashFlow),
        ("cash", StatementType::CashFlow),
        ("cash-flow", StatementType::CashFlow),
    ] {
        let q: BatchFinancialsQuery = from_query(&format!("symbols=AAPL&statement={spelling}"))
            .await
            .unwrap_or_else(|e| panic!("statement={spelling}: {e}"));
        assert_eq!(q.statement, want, "statement={spelling}");
    }
}

// -- indices region --------------------------------------------------------

#[tokio::test]
async fn indices_region_shorthands_the_old_parser_took_are_still_accepted() {
    for (spelling, want) in [
        ("americas", IndicesRegion::Americas),
        ("america", IndicesRegion::Americas),
        ("am", IndicesRegion::Americas),
        ("europe", IndicesRegion::Europe),
        ("eu", IndicesRegion::Europe),
        ("asia-pacific", IndicesRegion::AsiaPacific),
        ("asia_pacific", IndicesRegion::AsiaPacific),
        ("asia", IndicesRegion::AsiaPacific),
        ("apac", IndicesRegion::AsiaPacific),
        ("middle-east-africa", IndicesRegion::MiddleEastAfrica),
        ("mea", IndicesRegion::MiddleEastAfrica),
        ("emea", IndicesRegion::MiddleEastAfrica),
        ("currencies", IndicesRegion::Currencies),
        ("currency", IndicesRegion::Currencies),
        ("fx", IndicesRegion::Currencies),
    ] {
        let q: IndicesQuery = from_query(&format!("region={spelling}"))
            .await
            .unwrap_or_else(|e| panic!("region={spelling}: {e}"));
        assert_eq!(q.region, Some(want), "region={spelling}");
    }
}

// -- market region ---------------------------------------------------------

#[tokio::test]
async fn region_codes_parse_in_any_case() {
    for spelling in ["us", "Us", "US"] {
        let query = format!("region={spelling}");
        let summary: MarketSummaryQuery = from_query(&query).await.unwrap();
        let trending: TrendingQuery = from_query(&query).await.unwrap();
        let hours: HoursQuery = from_query(&query).await.unwrap();
        let search: SearchQuery = from_query(&format!("q=apple&{query}")).await.unwrap();
        let lookup: LookupQuery = from_query(&format!("q=apple&{query}")).await.unwrap();
        for region in [
            summary.region,
            trending.region,
            hours.region,
            search.region,
            lookup.region,
        ] {
            assert_eq!(region, Some(Region::UnitedStates), "region={spelling}");
        }
    }
}

#[tokio::test]
async fn an_unknown_region_is_a_400() {
    let app = query_route::<TrendingQuery>("/v2/trending")
        .layer(axum::middleware::from_fn(json_rejections));
    let (status, body) = get_status(app, "/v2/trending?region=zz").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(body.contains("region"), "{body}");
}

// -- custom screener body --------------------------------------------------

fn custom_screener_route() -> Router {
    Router::new().route(
        "/v2/screeners/custom",
        post(|Json(b): Json<CustomScreenerRequest>| async move {
            format!("{:?}/{:?}", b.quote_type, b.format)
        }),
    )
}

#[tokio::test]
async fn the_custom_screener_body_takes_a_quote_type_and_format() {
    for (body, want) in [
        (
            r#"{"quoteType":"equity","format":"raw"}"#,
            r#"Some("equity")/Some(Raw)"#,
        ),
        (
            r#"{"quoteType":"mutualfund","format":"fmt"}"#,
            r#"Some("mutualfund")/Some(Pretty)"#,
        ),
        (r#"{"format":"full"}"#, "None/Some(Both)"),
    ] {
        let (status, got) =
            post_status(custom_screener_route(), "/v2/screeners/custom", body).await;
        assert_eq!(status, StatusCode::OK, "body {body}");
        assert_eq!(got, want, "body {body}");
    }
}

#[tokio::test]
async fn the_custom_screener_body_rejects_the_retired_filters_shape() {
    let (status, _) = post_status(
        custom_screener_route(),
        "/v2/screeners/custom",
        r#"{"filters":[{"field":"region","operator":"eq","value":"us"}]}"#,
    )
    .await;
    assert!(status.is_client_error(), "{status}");
}

// -- snake_case aliases ----------------------------------------------------

#[tokio::test]
async fn vs_currency_accepts_camel_and_snake_spellings() {
    for spelling in ["vsCurrency", "vs_currency"] {
        let coins: CryptoCoinsQuery = from_query(&format!("{spelling}=eur&count=1"))
            .await
            .unwrap_or_else(|e| panic!("{spelling}: {e}"));
        assert_eq!(coins.vs_currency, "eur", "{spelling} on coins");
        let coin: CryptoCoinQuery = from_query(&format!("{spelling}=eur"))
            .await
            .unwrap_or_else(|e| panic!("{spelling}: {e}"));
        assert_eq!(coin.vs_currency, "eur", "{spelling} on coin");
    }
}

#[tokio::test]
async fn vs_currency_still_defaults_to_usd() {
    let coins: CryptoCoinsQuery = from_query("count=1").await.expect("CryptoCoinsQuery");
    assert_eq!(coins.vs_currency, "usd");
}

#[tokio::test]
async fn edgar_dates_accept_camel_and_snake_spellings() {
    for (start, end) in [("startDate", "endDate"), ("start_date", "end_date")] {
        let q: EdgarSearchQuery = from_query(&format!("q=x&{start}=2026-01-01&{end}=2026-02-01"))
            .await
            .unwrap_or_else(|e| panic!("{start}: {e}"));
        assert_eq!(q.start_date.as_deref(), Some("2026-01-01"), "{start}");
        assert_eq!(q.end_date.as_deref(), Some("2026-02-01"), "{end}");
    }
}

#[tokio::test]
async fn feeds_form_type_accepts_camel_and_snake_spellings() {
    for spelling in ["formType", "form_type"] {
        let q: FeedsQuery = from_query(&format!("{spelling}=8-K"))
            .await
            .unwrap_or_else(|e| panic!("{spelling}: {e}"));
        assert_eq!(q.form_type.as_deref(), Some("8-K"), "{spelling}");
    }
}

#[tokio::test]
async fn query_is_an_alias_of_q_on_every_text_search() {
    let q: SearchQuery = from_query("query=apple").await.expect("SearchQuery");
    assert_eq!(q.q, "apple");
    let q: LookupQuery = from_query("query=apple").await.expect("LookupQuery");
    assert_eq!(q.q, "apple");
    let q: EdgarSearchQuery = from_query("query=apple").await.expect("EdgarSearchQuery");
    assert_eq!(q.q, "apple");
    let q: SearchQuery = from_query("q=apple").await.expect("q still works");
    assert_eq!(q.q, "apple");
}

// -- quarter ---------------------------------------------------------------

#[tokio::test]
async fn quarter_accepts_prefixed_lowercase_and_bare_digits() {
    for spelling in ["Q4", "q4", "4"] {
        let q: EarningsTranscriptV2Query = from_query(&format!("quarter={spelling}"))
            .await
            .unwrap_or_else(|e| panic!("quarter={spelling}: {e}"));
        assert_eq!(q.quarter, Some(FiscalQuarter::Q4), "quarter={spelling}");
    }
}

#[tokio::test]
async fn an_unrecognized_quarter_is_a_400() {
    let app = query_route::<EarningsTranscriptV2Query>("/v2/earnings-transcript/{symbol}")
        .layer(axum::middleware::from_fn(json_rejections));
    let (status, _) = get_status(app, "/v2/earnings-transcript/AAPL?quarter=Q5").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

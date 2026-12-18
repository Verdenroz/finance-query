use chrono::NaiveDate;
use finance_query::{CalendarDetail, CalendarKind, Capability, Provider, Providers};
use mockito::{Matcher, Server};
use serde_json::json;

fn day(date: &str) -> NaiveDate {
    date.parse().unwrap()
}

#[cfg(feature = "fmp")]
async fn fmp_serves(
    path: &str,
    body: serde_json::Value,
    kind: CalendarKind,
) -> Vec<finance_query::MarketCalendarEntry> {
    let mut server = Server::new_async().await;
    let mock = server
        .mock("GET", path)
        .match_query(Matcher::Any)
        .with_body(body.to_string())
        .expect(1)
        .create_async()
        .await;
    let providers = Providers::builder()
        .providers([Provider::Fmp])
        .api_key(Provider::Fmp, "calendar-fixture")
        .endpoint(Provider::Fmp, server.url())
        .requests_per_minute(Provider::Fmp, 600_000)
        .route(Capability::CALENDAR, [Provider::Fmp])
        .build()
        .await
        .unwrap();
    let entries = providers
        .calendar()
        .fetch(kind, day("2024-01-01"), day("2024-01-31"))
        .await
        .unwrap();
    mock.assert_async().await;
    entries
}

#[cfg(feature = "fmp")]
#[tokio::test]
async fn fmp_serves_earnings() {
    let entries = fmp_serves(
        "/stable/earnings-calendar",
        json!([{"symbol": "MSFT", "date": "2024-01-25"}]),
        CalendarKind::Earnings,
    )
    .await;
    assert!(matches!(entries[0].detail, CalendarDetail::Earnings { .. }));
    assert_eq!(entries[0].date, Some(day("2024-01-25")));
    assert_eq!(entries[0].time, None);
}

#[cfg(feature = "fmp")]
#[tokio::test]
async fn fmp_serves_ipos() {
    let entries = fmp_serves(
        "/stable/ipos-calendar",
        json!([{"symbol": "NEW", "date": "2024-01-25"}]),
        CalendarKind::Ipo,
    )
    .await;
    assert!(matches!(entries[0].detail, CalendarDetail::Ipo { .. }));
}

#[cfg(feature = "fmp")]
#[tokio::test]
async fn fmp_serves_dividends() {
    let entries = fmp_serves(
        "/stable/dividends-calendar",
        json!([{"symbol": "KO", "date": "2024-01-25", "dividend": 0.5}]),
        CalendarKind::Dividend,
    )
    .await;
    assert!(matches!(entries[0].detail, CalendarDetail::Dividend { .. }));
}

#[cfg(feature = "fmp")]
#[tokio::test]
async fn fmp_serves_splits() {
    let entries = fmp_serves(
        "/stable/splits-calendar",
        json!([{"symbol": "NVDA", "date": "2024-01-25", "numerator": 10, "denominator": 1}]),
        CalendarKind::Split,
    )
    .await;
    assert!(matches!(entries[0].detail, CalendarDetail::Split { .. }));
}

#[cfg(feature = "fmp")]
#[tokio::test]
async fn fmp_serves_economic() {
    let entries = fmp_serves(
        "/stable/economic-calendar",
        json!([{"event": "CPI", "date": "2024-01-25 13:30:00", "country": "US"}]),
        CalendarKind::Economic,
    )
    .await;
    assert!(matches!(entries[0].detail, CalendarDetail::Economic { .. }));
    assert_eq!(entries[0].date, Some(day("2024-01-25")));
    assert_eq!(entries[0].time, Some(1_706_189_400));
}

#[cfg(feature = "massive")]
#[tokio::test]
async fn massive_serves_market_holidays() {
    let mut server = Server::new_async().await;
    let mock = server
        .mock("GET", "/v1/marketstatus/upcoming")
        .match_query(Matcher::Any)
        .with_body(
            json!([{"name": "Christmas", "date": "2026-12-25", "exchange": "NYSE", "status": "closed"}])
                .to_string(),
        )
        .expect(1)
        .create_async()
        .await;
    let providers = Providers::builder()
        .providers([Provider::Massive])
        .api_key(Provider::Massive, "calendar-fixture")
        .endpoint(Provider::Massive, server.url())
        .requests_per_minute(Provider::Massive, 600_000)
        .route(Capability::CALENDAR, [Provider::Massive])
        .build()
        .await
        .unwrap();
    let entries = providers.calendar().holidays().await.unwrap();
    assert!(matches!(
        entries[0].detail,
        CalendarDetail::MarketHoliday { .. }
    ));
    mock.assert_async().await;
}

#[cfg(feature = "fred")]
#[tokio::test]
async fn fred_serves_economic() {
    let mut server = Server::new_async().await;
    let mock = server
        .mock("GET", "/fred/releases/dates")
        .match_query(Matcher::Any)
        .with_body(
            json!({"release_dates": [
                {"release_id": 10, "release_name": "Consumer Price Index", "date": "2024-02-13"}
            ]})
            .to_string(),
        )
        .expect(1)
        .create_async()
        .await;
    let providers = Providers::builder()
        .providers([Provider::Fred])
        .api_key(Provider::Fred, "calendar-fixture")
        .endpoint(Provider::Fred, server.url())
        .route(Capability::CALENDAR, [Provider::Fred])
        .build()
        .await
        .unwrap();
    let entries = providers
        .calendar()
        .economic(day("2024-02-01"), day("2024-02-29"))
        .await
        .unwrap();
    assert!(matches!(entries[0].detail, CalendarDetail::Economic { .. }));
    mock.assert_async().await;
}

#[tokio::test]
async fn yahoo_serves_market_status() {
    let mut server = Server::new_async().await;
    server
        .mock("GET", "/v1/test/getcrumb")
        .with_body("mock-crumb")
        .create_async()
        .await;
    let mock = server
        .mock("GET", "/v6/finance/markettime")
        .match_query(Matcher::Any)
        .with_body(
            json!({"finance": {"marketTimes": [{"marketTime": [{
                "id": "us", "name": "U.S. markets", "status": "open",
                "open": "2026-08-03T13:30:00Z", "close": "2026-08-03T20:00:00Z",
                "time": "2026-08-03T15:00:00Z",
                "timezone": [{"dst": "true", "gmtoffset": "-14400", "short": "EDT", "$text": "America/New_York"}]
            }]}]}})
            .to_string(),
        )
        .expect(1)
        .create_async()
        .await;
    let providers = Providers::builder()
        .endpoint(Provider::Yahoo, server.url())
        .route(Capability::CALENDAR, [Provider::Yahoo])
        .build()
        .await
        .unwrap();
    let entries = providers.calendar().market_status().await.unwrap();
    assert!(matches!(
        entries[0].detail,
        CalendarDetail::MarketHoliday { .. }
    ));
    mock.assert_async().await;
}

#[tokio::test]
async fn calendar_serves_holidays_without_a_range() {
    let providers = Providers::builder()
        .providers([Provider::LocalMarketCalendar])
        .route(Capability::CALENDAR, [Provider::LocalMarketCalendar])
        .build()
        .await
        .unwrap();
    assert!(providers.calendar().holidays().await.is_ok());
}

#[tokio::test]
async fn calendar_rejects_a_range_that_ends_before_it_starts() {
    let providers = Providers::builder()
        .providers([Provider::LocalMarketCalendar])
        .route(Capability::CALENDAR, [Provider::LocalMarketCalendar])
        .build()
        .await
        .unwrap();
    let err = providers
        .calendar()
        .fetch(
            CalendarKind::MarketHoliday,
            day("2026-12-31"),
            day("2026-12-01"),
        )
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        finance_query::FinanceError::InvalidParameter { .. }
    ));
}

#[tokio::test]
async fn local_calendar_serves_market_holidays() {
    let providers = Providers::builder()
        .providers([Provider::LocalMarketCalendar])
        .route(Capability::CALENDAR, [Provider::LocalMarketCalendar])
        .build()
        .await
        .unwrap();
    let entries = providers
        .calendar()
        .fetch(
            CalendarKind::MarketHoliday,
            day("2026-12-01"),
            day("2026-12-31"),
        )
        .await
        .unwrap();
    assert!(entries.iter().any(|e| e.date == Some(day("2026-12-25"))));
}

#[cfg(feature = "fmp")]
#[tokio::test]
async fn unsupported_kind_falls_through_to_the_next_provider() {
    let server = Server::new_async().await;
    let providers = Providers::builder()
        .providers([Provider::Fmp, Provider::LocalMarketCalendar])
        .api_key(Provider::Fmp, "calendar-fixture")
        .endpoint(Provider::Fmp, server.url())
        .route(
            Capability::CALENDAR,
            [Provider::Fmp, Provider::LocalMarketCalendar],
        )
        .build()
        .await
        .unwrap();
    let entries = providers
        .calendar()
        .fetch(
            CalendarKind::MarketHoliday,
            day("2026-12-01"),
            day("2026-12-31"),
        )
        .await
        .unwrap();
    assert!(entries.iter().any(|e| e.date == Some(day("2026-12-25"))));
}

#[cfg(feature = "nasdaq")]
async fn nasdaq_serves(
    path: &str,
    query: (&str, &str),
    body: serde_json::Value,
    kind: CalendarKind,
    from: NaiveDate,
    to: NaiveDate,
) -> Vec<finance_query::MarketCalendarEntry> {
    let mut server = Server::new_async().await;
    let mock = server
        .mock("GET", path)
        .match_query(Matcher::UrlEncoded(query.0.into(), query.1.into()))
        .with_body(body.to_string())
        .expect(1)
        .create_async()
        .await;
    let providers = Providers::builder()
        .providers([Provider::Nasdaq])
        .endpoint(Provider::Nasdaq, server.url())
        .route(Capability::CALENDAR, [Provider::Nasdaq])
        .build()
        .await
        .unwrap();
    let entries = providers.calendar().fetch(kind, from, to).await.unwrap();
    mock.assert_async().await;
    entries
}

#[cfg(feature = "nasdaq")]
#[tokio::test]
async fn nasdaq_serves_earnings() {
    let entries = nasdaq_serves(
        "/api/calendar/earnings",
        ("date", "2026-08-25"),
        json!({"data": {"rows": [{"symbol": "BMO", "fiscalQuarterEnding": "Jul/2026"}]}}),
        CalendarKind::Earnings,
        day("2026-08-25"),
        day("2026-08-25"),
    )
    .await;
    assert!(matches!(entries[0].detail, CalendarDetail::Earnings { .. }));
}

#[cfg(feature = "nasdaq")]
#[tokio::test]
async fn nasdaq_serves_ipos() {
    let entries = nasdaq_serves(
        "/api/ipo/calendar",
        ("date", "2026-08"),
        json!({"data": {
            "priced": {"rows": [{"proposedTickerSymbol": "LYNX", "pricedDate": "8/19/2026"}]},
            "upcoming": {"upcomingTable": {"rows": []}},
            "filed": {"rows": []},
            "withdrawn": {"rows": []}
        }}),
        CalendarKind::Ipo,
        day("2026-08-01"),
        day("2026-08-31"),
    )
    .await;
    assert!(matches!(entries[0].detail, CalendarDetail::Ipo { .. }));
}

#[cfg(feature = "nasdaq")]
#[tokio::test]
async fn nasdaq_serves_dividends() {
    let entries = nasdaq_serves(
        "/api/calendar/dividends",
        ("date", "2026-08-25"),
        json!({"data": {"calendar": {"rows": [
            {"symbol": "CDW", "dividend_Ex_Date": "8/25/2026", "dividend_Rate": 0.63}
        ]}}}),
        CalendarKind::Dividend,
        day("2026-08-25"),
        day("2026-08-25"),
    )
    .await;
    assert!(matches!(entries[0].detail, CalendarDetail::Dividend { .. }));
}

#[cfg(feature = "nasdaq")]
#[tokio::test]
async fn nasdaq_serves_splits() {
    let entries = nasdaq_serves(
        "/api/calendar/splits",
        ("date", "2026-09-08"),
        json!({"data": {"rows": [
            {"symbol": "APH", "ratio": "2 : 1", "executionDate": "9/08/2026"}
        ]}}),
        CalendarKind::Split,
        day("2026-09-08"),
        day("2026-09-08"),
    )
    .await;
    assert!(matches!(entries[0].detail, CalendarDetail::Split { .. }));
}

#[cfg(feature = "alphavantage")]
async fn alphavantage_providers(server: &Server) -> Providers {
    Providers::builder()
        .providers([Provider::AlphaVantage])
        .api_key(Provider::AlphaVantage, "calendar-fixture")
        .endpoint(Provider::AlphaVantage, server.url())
        .requests_per_minute(Provider::AlphaVantage, 600_000)
        .route(Capability::CALENDAR, [Provider::AlphaVantage])
        .build()
        .await
        .unwrap()
}

#[cfg(feature = "alphavantage")]
#[tokio::test]
async fn alphavantage_serves_market_status() {
    let mut server = Server::new_async().await;
    let mock = server
        .mock("GET", "/query")
        .match_query(Matcher::UrlEncoded(
            "function".into(),
            "MARKET_STATUS".into(),
        ))
        .with_body(
            json!({"markets": [{
                "market_type": "Equity", "region": "United States",
                "primary_exchanges": "NASDAQ, NYSE", "local_open": "09:30",
                "local_close": "16:15", "current_status": "open", "notes": ""
            }]})
            .to_string(),
        )
        .expect(1)
        .create_async()
        .await;
    let providers = alphavantage_providers(&server).await;
    let entries = providers.calendar().market_status().await.unwrap();
    assert!(matches!(
        entries[0].detail,
        CalendarDetail::MarketHoliday { .. }
    ));
    mock.assert_async().await;
}

#[cfg(feature = "alphavantage")]
#[tokio::test]
async fn alphavantage_serves_the_earnings_calendar() {
    let mut server = Server::new_async().await;
    let mock = server
        .mock("GET", "/query")
        .match_query(Matcher::AllOf(vec![
            Matcher::UrlEncoded("function".into(), "EARNINGS_CALENDAR".into()),
            Matcher::UrlEncoded("horizon".into(), "3month".into()),
        ]))
        .with_body(
            "symbol,name,reportDate,fiscalDateEnding,estimate,currency,timeOfTheDay\nIBM,IBM Corp,2026-01-28,2025-12-31,3.5,USD,\n",
        )
        .expect(1)
        .create_async()
        .await;
    let providers = alphavantage_providers(&server).await;
    let entries = providers
        .scope(finance_query::alphavantage::earnings_calendar(
            finance_query::alphavantage::EarningsHorizon::ThreeMonths,
        ))
        .await
        .unwrap();
    assert_eq!(entries[0].symbol, "IBM");
    mock.assert_async().await;
}

#[cfg(feature = "alphavantage")]
#[tokio::test]
async fn alphavantage_serves_the_ipo_calendar() {
    let mut server = Server::new_async().await;
    let mock = server
        .mock("GET", "/query")
        .match_query(Matcher::UrlEncoded(
            "function".into(),
            "IPO_CALENDAR".into(),
        ))
        .with_body("symbol,name,ipoDate,priceRangeLow,priceRangeHigh,currency,exchange\nNEW,New Co,2026-02-01,15,17,USD,NASDAQ\n")
        .expect(1)
        .create_async()
        .await;
    let providers = alphavantage_providers(&server).await;
    let entries = providers
        .scope(finance_query::alphavantage::ipo_calendar())
        .await
        .unwrap();
    assert_eq!(entries[0].symbol.as_deref(), Some("NEW"));
    assert_eq!(entries[0].exchange.as_deref(), Some("NASDAQ"));
    mock.assert_async().await;
}

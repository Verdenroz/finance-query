use super::{Chart, Dividend, DividendAnalytics, GroupedBars, StockBar};
use crate::models::dataframe_test_util::{columns, days, micros};
use serde_json::json;

#[test]
fn stock_bar_columns() {
    let row: StockBar = serde_json::from_value(
        json!({"timestamp": 1, "open": 1.5, "high": 1.5, "low": 1.5, "close": 1.5, "volume": 1.5}),
    )
    .unwrap();
    let expected = [
        "timestamp:datetime[μs, UTC]",
        "open:f64",
        "high:f64",
        "low:f64",
        "close:f64",
        "volume:f64",
        "transactions:u64",
        "vwap:f64",
    ];
    let df = row.to_dataframe().unwrap();
    assert_eq!(columns(&df), expected);
    assert_eq!(df.height(), 1);

    let empty = <StockBar>::vec_to_dataframe(&[]).unwrap();
    assert_eq!(columns(&empty), expected);
    assert_eq!(empty.height(), 0);
}

#[test]
fn dividend_analytics_flattens_both_payments() {
    let dividend = |timestamp| -> Dividend {
        serde_json::from_value(json!({"timestamp": timestamp, "amount": 0.5})).unwrap()
    };
    let analytics = DividendAnalytics::from_dividends(&[dividend(86_400), dividend(172_800)]);
    let expected = [
        "total_paid:f64",
        "payment_count:u64",
        "average_payment:f64",
        "cagr:f64",
        "last_payment_timestamp:datetime[μs, UTC]",
        "last_payment_amount:f64",
        "last_payment_provider_id:cat",
        "first_payment_timestamp:datetime[μs, UTC]",
        "first_payment_amount:f64",
        "first_payment_provider_id:cat",
    ];
    let df = analytics.to_dataframe().unwrap();
    assert_eq!(columns(&df), expected);
    assert_eq!(df.height(), 1);
    assert_eq!(
        micros(&df, "last_payment_timestamp"),
        Some(2 * 86_400_000_000)
    );
    assert_eq!(micros(&df, "first_payment_timestamp"), Some(86_400_000_000));

    let none = DividendAnalytics::from_dividends(&[])
        .to_dataframe()
        .unwrap();
    assert_eq!(columns(&none), expected);
    assert_eq!(none.column("last_payment_amount").unwrap().null_count(), 1);

    let empty = <DividendAnalytics>::vec_to_dataframe(&[]).unwrap();
    assert_eq!(columns(&empty), expected);
    assert_eq!(empty.height(), 0);
}

fn daily_chart(zone: Option<&str>, interval: &str) -> Chart {
    serde_json::from_value(json!({
        "symbol": "7203.T",
        "meta": {"symbol": "7203.T", "exchangeTimezoneName": zone},
        "interval": interval,
        "candles": [
            {"timestamp": 1_704_380_400, "open": 1.0, "high": 1.0, "low": 1.0, "close": 1.0, "volume": 1.0}
        ]
    }))
    .unwrap()
}

#[test]
fn daily_chart_frame_has_the_exchange_local_date() {
    let tokyo = daily_chart(Some("Asia/Tokyo"), "1d")
        .to_dataframe()
        .unwrap();
    assert_eq!(
        columns(&tokyo)[..3],
        ["symbol:str", "timestamp:datetime[μs, UTC]", "date:date"]
    );
    assert_eq!(days(&tokyo, "date"), Some(19_727));

    let utc = daily_chart(None, "1wk").to_dataframe().unwrap();
    assert_eq!(days(&utc, "date"), Some(19_726));
}

#[test]
fn grouped_bars_frame_leads_with_the_ticker() {
    let candle = |timestamp| {
        serde_json::from_value(json!({
            "timestamp": timestamp, "open": 1.0, "high": 1.0, "low": 1.0, "close": 1.0, "volume": 1.0
        }))
        .unwrap()
    };
    let bars = GroupedBars(vec![("B".into(), candle(2)), ("A".into(), candle(1))]);
    let df = bars.to_dataframe().unwrap();
    assert_eq!(
        columns(&df)[..2],
        ["symbol:str", "timestamp:datetime[μs, UTC]"]
    );
    let symbols: Vec<_> = df.column("symbol").unwrap().str().unwrap().iter().collect();
    assert_eq!(symbols, [Some("B"), Some("A")]);

    let empty = GroupedBars::default().to_dataframe().unwrap();
    assert_eq!(columns(&empty), columns(&df));
    assert_eq!(empty.height(), 0);
}

#[test]
fn intraday_chart_frame_has_no_date() {
    let df = daily_chart(Some("Asia/Tokyo"), "5m")
        .to_dataframe()
        .unwrap();
    assert!(df.column("date").is_err());
}

#[test]
fn chart_frame_leads_with_its_symbol() {
    let chart: Chart = serde_json::from_value(json!({
        "symbol": "AAPL",
        "meta": {"symbol": "AAPL"},
        "candles": [
            {"timestamp": 1, "open": 1.0, "high": 1.0, "low": 1.0, "close": 1.0, "volume": 1.0},
            {"timestamp": 2, "open": 1.0, "high": 1.0, "low": 1.0, "close": 1.0, "volume": 1.0}
        ]
    }))
    .unwrap();
    let df = chart.to_dataframe().unwrap();
    assert_eq!(
        columns(&df)[..2],
        ["symbol:str", "timestamp:datetime[μs, UTC]"]
    );
    let symbols: Vec<_> = df.column("symbol").unwrap().str().unwrap().iter().collect();
    assert_eq!(symbols, [Some("AAPL"), Some("AAPL")]);
}

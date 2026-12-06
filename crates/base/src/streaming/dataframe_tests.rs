use super::alerts::{AlertCondition, AlertEvent};
#[cfg(feature = "polygon")]
use super::book::{BookLevel, OrderBookUpdate};
#[cfg(feature = "fred")]
use super::economic::SeriesUpdate;
#[cfg(feature = "polygon")]
use super::options::{Greeks, OptionContractUpdate};
use super::pricing::{MarketHoursType, OptionType, PriceUpdate, QuoteType};
#[cfg(feature = "polygon")]
use super::trades::TradeTick;
use crate::models::dataframe_test_util::{columns, micros};
use polars::prelude::DataType;
use serde_json::json;

#[cfg(any(feature = "polygon", feature = "fred"))]
fn assert_schema<T: crate::ToDataFrame>(row: &T, expected: &[&str]) {
    let df = row.to_dataframe().unwrap();
    assert_eq!(columns(&df), expected);
    assert_eq!(df.height(), 1);

    let empty = T::vec_to_dataframe(&[]).unwrap();
    assert_eq!(columns(&empty), expected);
    assert_eq!(empty.height(), 0);
}

#[test]
fn display_matches_serde_names() {
    for value in [QuoteType::AltSymbol, QuoteType::EcnQuote, QuoteType::Etf] {
        assert_eq!(
            json!(value.to_string()),
            serde_json::to_value(value).unwrap()
        );
    }
    for value in [OptionType::Call, OptionType::Put] {
        assert_eq!(
            json!(value.to_string()),
            serde_json::to_value(value).unwrap()
        );
    }
    for value in [
        MarketHoursType::PreMarket,
        MarketHoursType::ExtendedHoursMarket,
    ] {
        assert_eq!(
            json!(value.to_string()),
            serde_json::to_value(value).unwrap()
        );
    }
}

#[test]
fn price_update_columns() {
    let update = PriceUpdate {
        quote_type: QuoteType::Equity,
        market_hours: MarketHoursType::RegularMarket,
        ..Default::default()
    };
    let df = update.to_dataframe().unwrap();
    assert_eq!(df.width(), 33);
    assert_eq!(
        columns(&df)[..8],
        [
            "symbol:str",
            "price:f64",
            "timestamp:datetime[μs, UTC]",
            "currency:str",
            "exchange:str",
            "quote_type:enum",
            "market_hours:enum",
            "change_percent:f64",
        ]
    );
    assert_eq!(
        df.column("quote_type")
            .unwrap()
            .cat8()
            .unwrap()
            .iter_str()
            .next(),
        Some(Some("equity"))
    );
    assert_eq!(
        df.column("option_type").unwrap().dtype().to_string(),
        "enum"
    );
    assert_eq!(PriceUpdate::vec_to_dataframe(&[]).unwrap().width(), 33);
}

#[test]
fn price_update_timestamp_is_epoch_millis_as_microseconds() {
    let update = PriceUpdate {
        timestamp_ms: Some(1_700_000_000_000),
        ..Default::default()
    };
    let df = update.to_dataframe().unwrap();
    assert_eq!(micros(&df, "timestamp"), Some(1_700_000_000_000_000));
}

#[test]
fn equity_tick_leaves_option_and_crypto_fields_null() {
    let df = PriceUpdate::default().to_dataframe().unwrap();
    for name in [
        "option_type",
        "strike_price",
        "underlying_symbol",
        "open_interest",
        "expiration",
        "vol_24hr",
        "vol_all_currencies",
        "from_currency",
        "last_market",
        "circulating_supply",
        "market_cap",
    ] {
        assert_eq!(df.column(name).unwrap().null_count(), 1, "{name}");
    }
    assert_eq!(df.column("expiration").unwrap().dtype(), &DataType::Date);
}

#[test]
fn option_tick_keeps_its_fields_and_sizes_are_floats() {
    let update = PriceUpdate {
        quote_type: QuoteType::Option,
        strike_price: Some(150.0),
        underlying_symbol: Some("AAPL".into()),
        open_interest: Some(12.0),
        expiration: Some(1_737_072_000),
        day_volume: 5.0,
        bid_size: 3.0,
        ..Default::default()
    };
    let df = update.to_dataframe().unwrap();
    assert_eq!(df.column("strike_price").unwrap().null_count(), 0);
    assert_eq!(df.column("underlying_symbol").unwrap().null_count(), 0);
    assert_eq!(df.column("expiration").unwrap().null_count(), 0);
    let float = |name| df.column(name).unwrap().f64().unwrap().get(0);
    assert_eq!(float("open_interest"), Some(12.0));
    assert_eq!(float("day_volume"), Some(5.0));
    assert_eq!(float("bid_size"), Some(3.0));
    assert_eq!(df.column("vol_24hr").unwrap().null_count(), 1);
}

#[test]
fn open_interest_keeps_a_real_zero_and_nulls_an_absent_one_and_crypto_fields_on_crypto() {
    let option = PriceUpdate {
        quote_type: QuoteType::Option,
        open_interest: Some(0.0),
        ..Default::default()
    };
    let df = option.to_dataframe().unwrap();
    let open_interest = df.column("open_interest").unwrap().f64().unwrap().get(0);
    assert_eq!(open_interest, Some(0.0));

    let absent = PriceUpdate {
        quote_type: QuoteType::Option,
        ..Default::default()
    };
    let df = absent.to_dataframe().unwrap();
    assert_eq!(df.column("open_interest").unwrap().null_count(), 1);

    let crypto = PriceUpdate {
        quote_type: QuoteType::Cryptocurrency,
        vol_24hr: 0.0,
        market_cap: 5.0,
        ..Default::default()
    };
    let df = crypto.to_dataframe().unwrap();
    assert_eq!(
        df.column("vol_24hr").unwrap().f64().unwrap().get(0),
        Some(0.0)
    );
    assert_eq!(df.column("market_cap").unwrap().null_count(), 0);
    assert_eq!(df.column("strike_price").unwrap().null_count(), 1);
}

#[cfg(feature = "polygon")]
#[test]
fn book_level_and_greeks_columns() {
    assert_schema(&BookLevel::default(), &["price:f64", "size:f64"]);
    assert_schema(
        &Greeks::default(),
        &["delta:f64", "gamma:f64", "theta:f64", "vega:f64"],
    );
}

#[cfg(feature = "polygon")]
#[test]
fn trade_tick_columns_leave_out_conditions() {
    assert_schema(
        &TradeTick::default(),
        &[
            "symbol:str",
            "price:f64",
            "size:f64",
            "exchange:i32",
            "trade_id:str",
            "timestamp:datetime[μs, UTC]",
        ],
    );
}

#[cfg(feature = "polygon")]
#[test]
fn order_book_nests_both_sides() {
    let book = OrderBookUpdate {
        symbol: "BTC-USD".into(),
        bids: vec![BookLevel::default(), BookLevel::default()],
        asks: vec![BookLevel::default()],
        ..Default::default()
    };
    assert_schema(
        &book,
        &["symbol:str", "exchange:i32", "timestamp:datetime[μs, UTC]"],
    );
    assert_eq!(book.bids_dataframe().unwrap().height(), 2);
    assert_eq!(book.asks_dataframe().unwrap().height(), 1);

    let nested = book.to_nested_dataframe().unwrap();
    assert_eq!(nested.height(), 1);
    assert_eq!(
        columns(&nested)[3..],
        [
            "bids:list[struct[2]]".to_string(),
            "asks:list[struct[2]]".to_string()
        ]
    );
}

#[cfg(feature = "polygon")]
#[test]
fn option_contract_flattens_greeks() {
    let update = OptionContractUpdate {
        option_type: Some(OptionType::Put),
        greeks: Some(Greeks::default()),
        ..Default::default()
    };
    let df = update.to_dataframe().unwrap();
    let names = columns(&df);
    assert!(names.contains(&"option_type:enum".to_string()));
    assert_eq!(
        names[names.len() - 5..names.len() - 1],
        [
            "greeks_delta:f64",
            "greeks_gamma:f64",
            "greeks_theta:f64",
            "greeks_vega:f64",
        ]
    );
    assert_eq!(names.last().unwrap(), "timestamp:datetime[μs, UTC]");
    let expiration = OptionContractUpdate {
        expiration: Some(1_737_072_000),
        ..Default::default()
    };
    let days = expiration
        .to_dataframe()
        .unwrap()
        .column("expiration")
        .unwrap()
        .cast(&DataType::Int32)
        .unwrap();
    assert_eq!(days.i32().unwrap().get(0), Some(20_105));
    assert_eq!(
        df.column("option_type")
            .unwrap()
            .cat8()
            .unwrap()
            .iter_str()
            .next(),
        Some(Some("put"))
    );
    assert_eq!(
        columns(&OptionContractUpdate::vec_to_dataframe(&[]).unwrap()),
        names
    );
}

#[cfg(feature = "fred")]
#[test]
fn series_update_columns() {
    assert_schema(
        &SeriesUpdate {
            series_id: "FEDFUNDS".into(),
            date: "2024-01-01".into(),
            value: None,
            previous_value: None,
            revision: false,
            observed_at: 0,
        },
        &[
            "series_id:str",
            "date:date",
            "value:f64",
            "previous_value:f64",
            "revision:bool",
            "observed_at:datetime[μs, UTC]",
        ],
    );
}

#[test]
fn alert_event_flattens_the_tick_and_appends_the_condition_kind() {
    let event = AlertEvent {
        condition: AlertCondition::PriceAbove(1.0),
        previous_price: None,
        update: PriceUpdate::default(),
    };
    let df = event.to_dataframe().unwrap();
    assert_eq!(columns(&df)[..2], ["symbol:str", "previous_price:f64"]);
    assert_eq!(df.width(), 1 + 33 + 1);
    assert_eq!(columns(&df).last().unwrap(), "condition_kind:enum");
    assert_eq!(
        df.column("condition_kind")
            .unwrap()
            .cat8()
            .unwrap()
            .iter_str()
            .next(),
        Some(Some("price_above"))
    );

    let empty = AlertEvent::vec_to_dataframe(&[]).unwrap();
    assert_eq!(columns(&empty), columns(&df));
    assert_eq!(empty.height(), 0);

    let two = AlertEvent::vec_to_dataframe(&[event.clone(), event]).unwrap();
    assert_eq!(two.height(), 2);
}

#[test]
fn zero_stream_times_are_null() {
    #[cfg(feature = "polygon")]
    {
        let trade = TradeTick::default().to_dataframe().unwrap();
        assert_eq!(trade.column("timestamp").unwrap().null_count(), 1);
    }
    let price = PriceUpdate::default().to_dataframe().unwrap();
    assert_eq!(price.column("timestamp").unwrap().null_count(), 1);
}

use super::categories::parse_value;
use super::*;
use crate::error::FinanceError;
use crate::models::discovery::screeners::{ScreenerFundCategory, ScreenerPeerGroup};
use finance_query_types::constants::Region;
use finance_query_types::constants::exchange_codes::ExchangeCode;
use finance_query_types::constants::sectors::Sector;
use serde_json::json;

fn names<F: ScreenerField>() -> Vec<&'static str> {
    F::all().iter().map(|f| f.name()).collect()
}

#[test]
fn equity_field_names_round_trip() {
    for field in EquityField::all() {
        assert_eq!(&field.name().parse::<EquityField>().unwrap(), field);
        let json = serde_json::to_value(field).unwrap();
        assert_eq!(&serde_json::from_value::<EquityField>(json).unwrap(), field);
    }
}

#[test]
fn fund_field_names_round_trip() {
    for field in FundField::all() {
        assert_eq!(&field.name().parse::<FundField>().unwrap(), field);
        let json = serde_json::to_value(field).unwrap();
        assert_eq!(&serde_json::from_value::<FundField>(json).unwrap(), field);
    }
}

#[test]
fn field_names_are_unique_camel_case() {
    for list in [names::<EquityField>(), names::<FundField>()] {
        let mut sorted = list.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), list.len());
        for name in list {
            assert!(name.chars().next().unwrap().is_ascii_lowercase(), "{name}");
            assert!(name.chars().all(|c| c.is_ascii_alphanumeric()), "{name}");
        }
    }
}

#[test]
fn digit_led_segments_are_lowercase() {
    assert_eq!(EquityField::AvgVolume3M.name(), "avgVolume3m");
    assert_eq!(EquityField::PegRatio5Y.name(), "pegRatio5y");
    assert_eq!(EquityField::EpsDilutedGrowth1Y.name(), "epsDilutedGrowth1y");
}

#[test]
fn field_units_follow_the_table() {
    assert_eq!(EquityField::ReturnOnEquity.unit(), ScreenerUnit::Percent);
    assert_eq!(EquityField::MarketCap.unit(), ScreenerUnit::Currency);
    assert_eq!(EquityField::PeRatio.unit(), ScreenerUnit::Ratio);
    assert_eq!(FundField::RiskRating.unit(), ScreenerUnit::Score);
}

#[test]
fn unknown_field_names_are_rejected() {
    assert!("peratio.lasttwelvemonths".parse::<EquityField>().is_err());
    assert!("region".parse::<EquityField>().is_err());
    assert!("riskRating".parse::<EquityField>().is_err());
}

fn nested() -> EquityFilter {
    EquityRegion.is(Region::UnitedStates).and(
        EquityField::PeRatio
            .between(10.0, 25.0)
            .or(EquitySector.any_of([Sector::Technology, Sector::Healthcare])),
    )
}

#[test]
fn nested_tree_serializes_camel_case() {
    assert_eq!(
        serde_json::to_value(nested()).unwrap(),
        json!({"and": [
            {"field": "region", "op": "is", "value": "US"},
            {"or": [
                {"field": "peRatio", "op": "between", "value": [10.0, 25.0]},
                {"field": "sector", "op": "anyOf", "value": ["technology", "healthcare"]}
            ]}
        ]})
    );
}

#[test]
fn nested_tree_round_trips() {
    let json = serde_json::to_value(nested()).unwrap();
    assert_eq!(
        serde_json::from_value::<EquityFilter>(json).unwrap(),
        nested()
    );
}

fn parse_filter(value: serde_json::Value) -> Result<EquityFilter, String> {
    serde_json::from_value(value).map_err(|e| e.to_string())
}

#[test]
fn yahoo_keys_are_rejected() {
    let err = parse_filter(json!({"field": "peratio.lasttwelvemonths", "op": "gt", "value": 5}))
        .unwrap_err();
    assert!(err.contains("peratio.lasttwelvemonths"), "{err}");
}

#[test]
fn numeric_operator_on_categorical_field_is_rejected() {
    let err = parse_filter(json!({"field": "region", "op": "gt", "value": 5})).unwrap_err();
    assert!(err.contains("region") && err.contains("anyOf"), "{err}");
}

#[test]
fn categorical_operator_on_numeric_field_is_rejected() {
    let err = parse_filter(json!({"field": "peRatio", "op": "is", "value": 5})).unwrap_err();
    assert!(err.contains("peRatio") && err.contains("gt"), "{err}");
}

#[test]
fn malformed_conditions_are_rejected() {
    for bad in [
        json!({"and": []}),
        json!({"field": "peRatio", "op": "gt"}),
        json!({"field": "peRatio", "op": "gt", "value": "x"}),
        json!({"field": "peRatio", "op": "between", "value": [1]}),
        json!({"and": [], "or": []}),
        json!({"field": "region", "op": "is", "value": "ZZ"}),
        json!({"field": "region", "op": "anyOf", "value": []}),
        json!({"field": "peRatio", "op": "gt", "value": 1, "extra": true}),
    ] {
        assert!(parse_filter(bad.clone()).is_err(), "{bad}");
    }
}

#[test]
fn and_flattens_and_or_keeps_the_group() {
    let and = EquityField::Beta
        .gt(1.0)
        .and(EquityField::Beta.lt(2.0))
        .and(EquityField::Beta.lt(3.0));
    assert!(matches!(&and, ScreenerFilter::And(children) if children.len() == 3));
    let mixed = EquityField::Beta
        .gt(1.0)
        .or(EquityField::Beta.lt(0.0))
        .and(EquityField::Beta.lt(3.0));
    assert!(matches!(&mixed, ScreenerFilter::And(children) if children.len() == 2));
}

#[test]
fn query_filter_ands_onto_the_root() {
    let query = EquityScreenerQuery::new()
        .filter(EquityField::Beta.gt(1.0))
        .filter(EquityField::Beta.lt(2.0));
    let expected = ScreenerFilter::all([EquityField::Beta.gt(1.0), EquityField::Beta.lt(2.0)]);
    assert_eq!(query.get_filter(), Some(&expected));
}

#[test]
fn query_deserializes_the_documented_body() {
    let body = json!({
        "quoteType": "equity", "size": 50,
        "sort": {"field": "marketCap", "order": "desc"},
        "columns": ["returnOnEquity"],
        "filter": {"and": [
            {"field": "region", "op": "is", "value": "US"},
            {"or": [
                {"field": "peRatio", "op": "between", "value": [10, 25]},
                {"field": "sector", "op": "anyOf", "value": ["technology", "healthcare"]}
            ]}
        ]}
    });
    let query: EquityScreenerQuery = serde_json::from_value(body).unwrap();
    let expected = EquityScreenerQuery::new()
        .count(50)
        .unwrap()
        .columns([EquityField::ReturnOnEquity])
        .filter(nested());
    assert_eq!(query, expected);
}

#[test]
fn query_serialization_round_trips() {
    let query = EquityScreenerQuery::most_shorted()
        .offset(50)
        .columns([EquityField::Beta]);
    let json = serde_json::to_value(&query).unwrap();
    assert_eq!(json["quoteType"], "equity");
    assert_eq!(json["count"], 25);
    assert_eq!(
        json["sort"],
        json!({"field": "shortPercentOfFloat", "order": "desc"})
    );
    assert_eq!(
        serde_json::from_value::<EquityScreenerQuery>(json).unwrap(),
        query
    );
}

#[test]
fn query_page_size_reads_count_or_size() {
    for body in [json!({"count": 50}), json!({"size": 50})] {
        let query: EquityScreenerQuery = serde_json::from_value(body).unwrap();
        assert_eq!(query.get_count(), 50);
    }
}

#[test]
fn query_rejects_oversized_pages_and_other_quote_types() {
    for big in [json!({"count": 251}), json!({"size": 251})] {
        assert!(serde_json::from_value::<EquityScreenerQuery>(big).is_err());
    }
    let fund = json!({"quoteType": "mutualfund"});
    assert!(serde_json::from_value::<EquityScreenerQuery>(fund.clone()).is_err());
    assert!(serde_json::from_value::<FundScreenerQuery>(fund).is_ok());
    let yahoo = json!({"sortField": "peratio.lasttwelvemonths"});
    assert!(serde_json::from_value::<EquityScreenerQuery>(yahoo).is_err());
}

#[test]
fn query_size_above_the_maximum_is_invalid() {
    assert!(matches!(
        EquityScreenerQuery::new().count(251),
        Err(FinanceError::InvalidParameter { .. })
    ));
    assert_eq!(
        EquityScreenerQuery::new().count(250).unwrap().get_count(),
        250
    );
}

#[test]
fn a_zero_page_size_is_invalid() {
    assert!(matches!(
        EquityScreenerQuery::new().count(0),
        Err(FinanceError::InvalidParameter { .. })
    ));
    assert!(matches!(
        ScreenerOptions::new().count(0),
        Err(FinanceError::InvalidParameter { .. })
    ));
    assert!(serde_json::from_value::<EquityScreenerQuery>(json!({"size": 0})).is_err());
}

#[test]
fn fund_query_filters_fund_categories() {
    let query = FundScreenerQuery::new()
        .filter(FundExchange.is(ExchangeCode::Nas))
        .filter(FundField::RiskRating.lte(3.0));
    let json = serde_json::to_value(&query).unwrap();
    assert_eq!(
        json["filter"]["and"][0],
        json!({"field": "exchange", "op": "is", "value": "NAS"})
    );
}

#[test]
fn field_info_lists_every_field() {
    let equity = ScreenerFieldInfo::all(ScreenerQuoteType::Equity);
    for field in EquityField::all() {
        let info = equity.iter().find(|i| i.name == field.name()).unwrap();
        assert_eq!(info.kind, ScreenerFieldKind::Numeric);
        assert_eq!(info.unit, Some(field.unit()));
        assert!(!info.description.is_empty());
    }
    for name in ["region", "sector", "industry", "exchange", "peerGroup"] {
        let info = equity.iter().find(|i| i.name == name).unwrap();
        assert_eq!(info.kind, ScreenerFieldKind::Categorical);
        assert!(!info.values.is_empty(), "{name}");
    }
    assert_eq!(equity.len(), EquityField::all().len() + 5);

    let fund = ScreenerFieldInfo::all(ScreenerQuoteType::MutualFund);
    for field in FundField::all() {
        assert!(fund.iter().any(|i| i.name == field.name()));
    }
    for name in ["category", "exchange"] {
        assert!(
            fund.iter()
                .any(|i| i.name == name && i.kind == ScreenerFieldKind::Categorical)
        );
    }
}

#[test]
fn field_info_lists_operators_by_wire_name() {
    let equity = serde_json::to_value(ScreenerFieldInfo::all(ScreenerQuoteType::Equity)).unwrap();
    let operators = |name: &str| {
        equity
            .as_array()
            .unwrap()
            .iter()
            .find(|info| info["name"] == name)
            .unwrap()["operators"]
            .clone()
    };
    assert_eq!(
        operators("peRatio"),
        json!(["gt", "gte", "lt", "lte", "eq", "between"])
    );
    assert_eq!(operators("sector"), json!(["is", "anyOf"]));
}

#[test]
fn every_listed_categorical_value_parses() {
    for info in ScreenerFieldInfo::all(ScreenerQuoteType::Equity) {
        for value in &info.values {
            let wire = json!({"field": info.name, "op": "is", "value": value});
            assert!(parse_filter(wire).is_ok(), "{}: {value}", info.name);
        }
    }
    for info in ScreenerFieldInfo::all(ScreenerQuoteType::MutualFund) {
        for value in &info.values {
            let wire = json!({"field": info.name, "op": "is", "value": value});
            let parsed: Result<FundFilter, _> = serde_json::from_value(wire);
            assert!(parsed.is_ok(), "{}: {value}", info.name);
        }
    }
}

fn category_filter(
    field: &str,
    value: serde_json::Value,
) -> Result<EquityFilter, serde_json::Error> {
    let op = if value.is_array() { "anyOf" } else { "is" };
    serde_json::from_value(json!({"field": field, "op": op, "value": value}))
}

#[test]
fn categorical_values_parse_in_any_case_and_in_the_spelling_rows_report() {
    for (field, value) in [
        ("region", "us"),
        ("region", "US"),
        ("sector", "Technology"),
        ("sector", "consumer cyclical"),
        ("industry", "Banks—Regional"),
        ("industry", "banks-regional"),
        ("exchange", "nms"),
        ("peerGroup", "software & services"),
    ] {
        assert!(
            category_filter(field, json!(value)).is_ok(),
            "{field}: {value}"
        );
    }
    assert!(category_filter("sector", json!(["Technology", "energy"])).is_ok());
    let err = category_filter("sector", json!("Tech"))
        .unwrap_err()
        .to_string();
    assert!(err.contains("\"Tech\"") && err.contains("sector"), "{err}");
}

#[test]
fn every_spelling_a_value_reports_parses_back_to_it() {
    fn check<V: ScreenerValue + PartialEq + std::fmt::Debug>() {
        for &value in V::all() {
            let canonical = serde_json::to_value(value).unwrap();
            let spellings =
                std::iter::once(canonical.as_str().unwrap().to_string()).chain(value.spellings());
            for spelling in spellings {
                let parsed = parse_value::<V>(&spelling).unwrap();
                assert_eq!(
                    serde_json::to_value(parsed).unwrap(),
                    canonical,
                    "{spelling}"
                );
            }
        }
    }
    check::<Region>();
    check::<Sector>();
    check::<finance_query_types::constants::industries::Industry>();
    check::<ExchangeCode>();
    check::<ScreenerPeerGroup>();
    check::<ScreenerFundCategory>();
}

#[test]
fn sort_takes_a_partial_object_and_rejects_everything_else() {
    let sorted = |sort: serde_json::Value| {
        serde_json::from_value::<EquityScreenerQuery>(json!({"sort": sort}))
    };
    let default_field = EquityScreenerQuery::new().get_sort_field();
    let q = sorted(json!({"order": "ASC"})).unwrap();
    assert_eq!(
        (q.get_sort_field(), q.get_sort_order()),
        (default_field, SortOrder::Ascending)
    );
    let q = sorted(json!({"field": "peRatio"})).unwrap();
    assert_eq!(
        (q.get_sort_field(), q.get_sort_order()),
        (EquityField::PeRatio, SortOrder::Descending)
    );
    for bad in [
        json!("peRatio"),
        json!({"field": "peRatio", "direction": "asc"}),
        json!({"order": "sideways"}),
        json!({"field": "intradaymarketcap"}),
    ] {
        assert!(sorted(bad.clone()).is_err(), "{bad}");
    }
}

fn page(
    offset: u32,
    records: u32,
    total: impl Into<Option<u64>>,
) -> CustomScreenerResults<EquityField> {
    serde_json::from_value(
        json!({"rows": [], "total": total.into(), "offset": offset, "records": records, "skipped": 0}),
    )
    .unwrap()
}

#[test]
fn an_unknown_total_pages_until_a_page_is_empty() {
    assert_eq!(page(0, 25, None).next_offset(), Some(25));
    assert_eq!(page(25, 0, None).next_offset(), None);
}

#[test]
fn pages_know_whether_more_follow() {
    assert_eq!(page(0, 25, 60).next_offset(), Some(25));
    assert!(page(25, 25, 60).has_more());
    assert_eq!(page(50, 10, 60).next_offset(), None);
    assert!(!page(0, 0, 60).has_more());
}

#[test]
fn page_after_moves_the_offset_and_keeps_the_rest() {
    let query = EquityScreenerQuery::most_shorted().count(25).unwrap();
    let next = query.page_after(&page(0, 25, 60)).unwrap();
    assert_eq!(next.get_offset(), 25);
    assert_eq!(next.get_filter(), query.get_filter());
    assert!(query.page_after(&page(50, 10, 60)).is_none());
}

#[test]
fn row_serializes_quote_and_values() {
    let row: ScreenerRow<EquityField> = serde_json::from_value(json!({
        "quote": {
            "symbol": "AAPL", "shortName": "Apple", "quoteType": "EQUITY", "exchange": "NMS",
            "regularMarketPrice": {"raw": 1.0}, "regularMarketChange": {"raw": 0.0},
            "regularMarketChangePercent": {"raw": 0.0}
        },
        "values": {"returnOnEquity": {"raw": 142.5, "fmt": "142.50%"}}
    }))
    .unwrap();
    assert_eq!(row.get(EquityField::ReturnOnEquity), Some(142.5));
    assert_eq!(row.formatted(EquityField::ReturnOnEquity), Some("142.50%"));
    assert_eq!(row.get(EquityField::Beta), None);
    let json = serde_json::to_value(&row).unwrap();
    assert_eq!(
        json["values"]["returnOnEquity"],
        json!({"fmt": "142.50%", "raw": 142.5})
    );
    assert!(json.get("categories").is_none());
}

#[cfg(feature = "dataframe")]
#[test]
fn dataframe_has_snake_case_value_and_category_columns() {
    let results: CustomScreenerResults<EquityField> = serde_json::from_value(json!({
        "rows": [{
            "quote": {
                "symbol": "AAPL", "shortName": "Apple", "quoteType": "EQUITY", "exchange": "NMS",
                "regularMarketPrice": {"raw": 1.0}, "regularMarketChange": {"raw": 0.0},
                "regularMarketChangePercent": {"raw": 0.0}
            },
            "values": {"returnOnEquity": {"raw": 142.5}, "marketCap": {"raw": 1.0}},
            "categories": {"sector": "Technology", "peerGroup": "Software & Services", "exchange": "NMS"}
        }],
        "total": 1, "offset": 0, "records": 1, "skipped": 0
    }))
    .unwrap();
    let df = results.to_dataframe().unwrap();
    assert_eq!(df.height(), 1);
    assert_eq!(
        df.column("return_on_equity").unwrap().f64().unwrap().get(0),
        Some(142.5)
    );
    assert!(df.column("returnOnEquity").is_err());
    assert_eq!(
        df.column("sector").unwrap().str().unwrap().get(0),
        Some("Technology")
    );
    assert!(df.column("peer_group").is_ok());
    assert_eq!(
        df.get_column_names()
            .iter()
            .filter(|c| c.as_str() == "exchange")
            .count(),
        1
    );
}

#[cfg(feature = "dataframe")]
#[test]
fn requested_columns_replace_quote_columns_of_the_same_name() {
    let results: CustomScreenerResults<EquityField> = serde_json::from_value(json!({
        "rows": [{
            "quote": {
                "symbol": "AAPL", "shortName": "Apple", "quoteType": "EQUITY", "exchange": "NMS",
                "regularMarketPrice": {"raw": 1.0}, "regularMarketChange": {"raw": 0.0},
                "regularMarketChangePercent": {"raw": 0.0}
            },
            "values": {"fiftyTwoWeekHigh": {"raw": 199.5}, "priceToBook": {"raw": 12.5}}
        }],
        "total": 1, "offset": 0, "records": 1, "skipped": 0
    }))
    .unwrap();
    let df = results.to_dataframe().unwrap();
    let value = |name: &str| df.column(name).unwrap().f64().unwrap().get(0);
    assert_eq!(value("fifty_two_week_high"), Some(199.5));
    assert_eq!(value("price_to_book"), Some(12.5));
}

#[test]
fn quote_type_serializes_lowercase_and_deserializes_every_spelling() {
    assert_eq!(
        serde_json::to_value(ScreenerQuoteType::MutualFund).unwrap(),
        json!("mutualfund")
    );
    assert_eq!(
        serde_json::to_value(ScreenerQuoteType::Equity).unwrap(),
        json!("equity")
    );
    for (raw, expected) in [
        ("EQUITY", ScreenerQuoteType::Equity),
        ("stocks", ScreenerQuoteType::Equity),
        ("Mutual_Fund", ScreenerQuoteType::MutualFund),
        ("mutual-fund", ScreenerQuoteType::MutualFund),
    ] {
        assert_eq!(
            serde_json::from_value::<ScreenerQuoteType>(json!(raw)).unwrap(),
            expected
        );
    }
    assert!(serde_json::from_value::<ScreenerQuoteType>(json!("etf")).is_err());
}

#[test]
fn sort_order_parses_and_displays() {
    for (raw, expected) in [
        ("asc", SortOrder::Ascending),
        ("Ascending", SortOrder::Ascending),
        ("DESC", SortOrder::Descending),
        ("descending", SortOrder::Descending),
    ] {
        assert_eq!(raw.parse::<SortOrder>().unwrap(), expected);
        assert_eq!(
            serde_json::from_value::<SortOrder>(json!(raw)).unwrap(),
            expected
        );
    }
    assert!("up".parse::<SortOrder>().is_err());
    assert_eq!(SortOrder::Ascending.to_string(), "asc");
    assert_eq!(SortOrder::Descending.to_string(), "desc");
}

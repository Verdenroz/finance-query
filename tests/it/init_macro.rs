use finance_query::{CalendarDetail, ChartMeta, ForexQuote, Interval, News, Spark, init};
use finance_query_derive::Init;

#[derive(Debug, Default, PartialEq, Init)]
struct Wrapper<T> {
    inner: Option<T>,
    count: u32,
}

#[derive(Debug, PartialEq, Init)]
#[allow(dead_code)]
enum Slot<T> {
    Empty,
    #[non_exhaustive]
    Full {
        value: T,
        count: u32,
    },
}

impl<T> Slot<T> {
    fn full(value: T) -> Self {
        init!(<Self>::Full { value, count: 1 })
    }
}

impl<T> Wrapper<T> {
    fn counted(inner: T, count: u32) -> Self {
        init!(Self {
            inner: Some(inner),
            count,
        })
    }
}

fn wrap<T>(x: T) -> Wrapper<T> {
    init!(Wrapper<T> {
        inner: Some(x),
        count: 0
    })
}

#[derive(Debug)]
struct NeedsBase {
    id: u8,
    name: String,
}

fn quote() -> ForexQuote {
    init!(ForexQuote {
        symbol: "EURUSD".to_string(),
        base_currency: Some("EUR".to_string()),
        quote_currency: Some("USD".to_string()),
        bid: Some(1.08),
        ask: None,
        price: None,
        change: None,
        change_percent: None,
        timestamp: None,
    })
}

#[test]
fn literal_form_sets_every_field() {
    let quote = quote();
    assert_eq!(quote.symbol, "EURUSD");
    assert_eq!(quote.bid, Some(1.08));
    assert_eq!(quote.ask, None);
}

#[test]
fn base_form_overrides_listed_fields() {
    let updated = init!(ForexQuote {
        price: Some(1.1),
        ..quote()
    });
    assert_eq!(updated.symbol, "EURUSD");
    assert_eq!(updated.bid, Some(1.08));
    assert_eq!(updated.price, Some(1.1));
}

#[test]
fn default_base_opts_into_defaults() {
    let quote = init!(ForexQuote {
        bid: Some(1.0),
        ..Default::default()
    });
    assert_eq!(quote.bid, Some(1.0));
    assert_eq!(quote.symbol, "");
}

#[test]
fn base_form_accepts_non_default_base() {
    let built = init!(NeedsBase {
        name: "x".to_string(),
        ..NeedsBase {
            id: 7,
            name: String::new()
        }
    });
    assert_eq!((built.id, built.name.as_str()), (7, "x"));
}

#[test]
fn shorthand_fields_read_locals() {
    let symbol = "GBPUSD".to_string();
    let price = Some(1.3);
    let quote = init!(ForexQuote {
        symbol,
        price,
        base_currency: None,
        quote_currency: None,
        bid: None,
        ask: None,
        change: None,
        change_percent: None,
        timestamp: None,
    });
    assert_eq!(quote.symbol, "GBPUSD");
    assert_eq!(quote.price, Some(1.3));
}

#[test]
fn empty_and_trailing_comma_forms() {
    let base = ForexQuote::default();
    assert_eq!(init!(ForexQuote { ..base }).bid, None);
    let base = ForexQuote::default();
    assert_eq!(
        init!(ForexQuote {
            bid: Some(1.0),
            ..base,
        })
        .bid,
        Some(1.0)
    );
}

#[test]
fn generic_struct() {
    let built = init!(Wrapper<u8> {
        inner: Some(1),
        count: 2
    });
    assert_eq!(
        built,
        Wrapper {
            inner: Some(1),
            count: 2
        }
    );
    let turbofish = init!(Wrapper::<u8> {
        inner: Some(3),
        count: 0
    });
    assert_eq!(turbofish.count, 0);
    let inferred = init!(Wrapper {
        count: 4,
        ..turbofish
    });
    assert_eq!((inferred.inner, inferred.count), (Some(3), 4));
}

#[test]
fn cfg_gated_fields() {
    let quote = init!(ForexQuote {
        #[cfg(any())]
        not_a_field: 1,
        symbol: "X".to_string(),
        base_currency: None,
        quote_currency: None,
        bid: Some(1.0),
        ask: None,
        price: None,
        change: None,
        change_percent: None,
        timestamp: None,
    });
    assert_eq!(quote.bid, Some(1.0));

    let base = ForexQuote::default();
    let quote = init!(ForexQuote {
        #[cfg(any())]
        not_a_field: 1,
        #[cfg(all())]
        ask: Some(2.0),
        ..base
    });
    assert_eq!(quote.ask, Some(2.0));
}

#[test]
fn cfg_gated_field_is_left_out_of_the_strict_list() {
    let news = init!(News {
        title: "t".to_string(),
        link: "l".to_string(),
        source: "s".to_string(),
        image: "i".to_string(),
        time: "now".to_string(),
        published_at: None,
        provider_id: None,
    });
    assert_eq!(news.title, "t");
}

fn earnings_fields(detail: CalendarDetail) -> (Option<f64>, Option<String>, Option<f64>) {
    let CalendarDetail::Earnings {
        eps,
        company,
        revenue,
        ..
    } = detail
    else {
        panic!("not an earnings detail");
    };
    (eps, company, revenue)
}

#[test]
fn non_exhaustive_variant_from_blank_base() {
    let company = Some("ACME".to_string());
    for detail in [
        init!(CalendarDetail::Earnings {
            eps: Some(1.2),
            company: company.clone(),
            ..CalendarDetail::earnings()
        }),
        init!(<CalendarDetail>::Earnings {
            eps: Some(1.2),
            company,
            ..CalendarDetail::earnings()
        }),
    ] {
        assert_eq!(
            earnings_fields(detail),
            (Some(1.2), Some("ACME".to_string()), None)
        );
    }
}

#[test]
fn strict_variant_sets_every_field() {
    let detail = init!(<CalendarDetail>::Earnings {
        eps: Some(1.2),
        eps_estimated: None,
        revenue: None,
        revenue_estimated: None,
        fiscal_date_ending: None,
        time: None,
        company: Some("ACME".to_string()),
        estimate_count: None,
        surprise_percent: None,
        previous_eps: None,
        previous_report_date: None,
        market_cap: None,
    });
    assert_eq!(
        earnings_fields(detail),
        (Some(1.2), Some("ACME".to_string()), None)
    );
}

#[test]
fn generic_fn_builds_generic_struct() {
    assert_eq!(
        wrap("x"),
        Wrapper {
            inner: Some("x"),
            count: 0
        }
    );
}

#[test]
fn self_in_impl_builds_struct() {
    assert_eq!(Wrapper::counted(5u8, 2).count, 2);
}

#[test]
fn self_in_impl_builds_variant() {
    assert_eq!(
        Slot::full('a'),
        Slot::Full {
            value: 'a',
            count: 1
        }
    );
}

#[test]
fn generic_enum_variant_in_generic_fn() {
    fn build<T>(value: T) -> Slot<T> {
        init!(<Slot<T>>::Full { value, count: 3 })
    }
    assert_eq!(build(1u8), Slot::Full { value: 1, count: 3 });
}

#[test]
fn builds_a_base_model_marked_non_exhaustive() {
    let paragraph = init!(finance_query::TranscriptParagraph {
        speaker: Some("Cook".to_string()),
        role: None,
        company: None,
        start: 0.0,
        end: 0.5,
        text: "Up.".to_string(),
    });
    assert_eq!(paragraph.text, "Up.");
}

#[cfg(feature = "indicators")]
#[test]
fn builds_a_types_model_marked_non_exhaustive() {
    let macd = init!(finance_query::indicators::MacdData {
        line: Some(1.0),
        ..Default::default()
    });
    assert_eq!(macd.line, Some(1.0));
    assert_eq!(macd.signal, None);
}

#[test]
fn spark_builds_without_default() {
    let spark = init!(Spark {
        symbol: "AAPL".to_string(),
        meta: init!(ChartMeta {
            symbol: "AAPL".to_string(),
            ..Default::default()
        }),
        timestamps: vec![1, 2],
        closes: vec![10.0, 11.0],
        interval: Some(Interval::OneDay),
        range: None,
    });
    assert_eq!(spark.symbol, "AAPL");
    assert_eq!(spark.meta.symbol, "AAPL");
    assert_eq!(spark.closes, [10.0, 11.0]);
}

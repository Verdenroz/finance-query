use serde_json::{Value, json};

use super::fixtures::{assert_same_trades, daily_candles};
use super::node::CondNode;
use super::table::{Kind, REFS, RefDef, Req};
use super::{SpecLimits, StrategySpec, build};
use crate::condition::{Condition, held_for_bars, stop_loss, trailing_stop};
use crate::config::BacktestConfig;
use crate::engine::BacktestEngine;
use crate::error::BacktestError;
use crate::refs::*;
use crate::strategy::{Strategy, StrategyBuilder};
use finance_query_types::constants::Interval;

fn doc(entry: Value) -> Value {
    json!({"entry": entry, "exit": {"below": ["close", 0]}})
}

fn ref_doc(reference: &Value) -> Value {
    doc(json!({"above": [reference, 0]}))
}

fn invalid(v: Value) -> (String, String) {
    match StrategySpec::from_value(v) {
        Err(BacktestError::InvalidSpec { path, reason }) => (path, reason),
        other => panic!("expected InvalidSpec, got {other:?}"),
    }
}

fn assert_invalid(v: Value, path: &str, reason: &str) {
    let (got_path, got_reason) = invalid(v);
    assert_eq!(got_path, path);
    assert!(got_reason.contains(reason), "{got_reason}");
}

fn ref_key(reference: &Value) -> String {
    let spec = StrategySpec::from_value(ref_doc(reference)).unwrap();
    let CondNode::Compare(_, left, _) = &spec.tree.entry else {
        panic!("entry is not a comparison");
    };
    build::reference(left).key().to_string()
}

fn canonical_ref(reference: &Value) -> Value {
    let spec = StrategySpec::from_value(ref_doc(reference)).unwrap();
    spec.to_value()["entry"]["above"][0].clone()
}

fn bare_rows() -> Vec<(&'static str, String)> {
    vec![
        ("close", close().key().into()),
        ("open", open().key().into()),
        ("high", high().key().into()),
        ("low", low().key().into()),
        ("volume", volume().key().into()),
        ("typicalPrice", typical_price().key().into()),
        ("medianPrice", median_price().key().into()),
        ("priceChangeRate", price_change_rate().key().into()),
        ("gapRate", gap_rate().key().into()),
        ("candleRange", candle_range().key().into()),
        ("candleBody", candle_body().key().into()),
        ("isBullish", is_bullish().key().into()),
        ("isBearish", is_bearish().key().into()),
        ("trueRange", true_range().key().into()),
        ("obv", obv().key().into()),
        ("vwap", vwap().key().into()),
        (
            "accumulationDistribution",
            accumulation_distribution().key().into(),
        ),
        ("chaikinOscillator", chaikin_oscillator().key().into()),
        ("balanceOfPower", balance_of_power(None).key().into()),
    ]
}

fn period_rows() -> Vec<(&'static str, String)> {
    vec![
        ("sma", sma(20).key().into()),
        ("ema", ema(20).key().into()),
        ("wma", wma(20).key().into()),
        ("dema", dema(20).key().into()),
        ("tema", tema(20).key().into()),
        ("hma", hma(20).key().into()),
        ("vwma", vwma(20).key().into()),
        ("mcginleyDynamic", mcginley_dynamic(20).key().into()),
        ("rsi", rsi(20).key().into()),
        ("cci", cci(20).key().into()),
        ("williamsR", williams_r(20).key().into()),
        ("cmo", cmo(20).key().into()),
        ("momentum", momentum(20).key().into()),
        ("roc", roc(20).key().into()),
        ("mfi", mfi(20).key().into()),
        ("adx", adx(20).key().into()),
        ("choppinessIndex", choppiness_index(20).key().into()),
        ("atr", atr(20).key().into()),
        ("cmf", cmf(20).key().into()),
        ("relativeVolume", relative_volume(20).key().into()),
        ("balanceOfPower", balance_of_power(Some(20)).key().into()),
    ]
}

fn object_rows() -> Vec<(Value, String)> {
    let m = macd(12, 26, 9);
    let b = bollinger_bands(20, 2.0);
    let k = keltner_channels(20, 10, 1.5);
    let d = donchian_channels(20);
    let s = stochastic(14, 3, 3);
    let sr = stochastic_rsi(14, 14, 3, 3);
    let st = supertrend(10, 3.0);
    let a = aroon(25);
    let i = ichimoku(9, 26, 52, 26, 26);
    let e = elder_ray(13);
    let macd_p = json!({"fast": 12, "slow": 26, "signal": 9});
    let boll_p = json!({"period": 20, "stdDev": 2});
    let kelt_p = json!({"period": 20, "multiplier": 1.5, "atrPeriod": 10});
    let stoch_p = json!({"kPeriod": 14, "kSlow": 3, "dPeriod": 3});
    let srsi_p = json!({"rsiPeriod": 14, "stochPeriod": 14, "kPeriod": 3, "dPeriod": 3});
    let with = |name: &str, params: &Value, output: &str| {
        let mut body = params.clone();
        body["output"] = json!(output);
        json!({ name: body })
    };
    vec![
        (
            json!({"alma": {"period": 9, "offset": 0.85, "sigma": 6}}),
            alma(9, 0.85, 6.0).key().into(),
        ),
        (
            json!({"awesomeOscillator": {"fast": 5, "slow": 34}}),
            awesome_oscillator(5, 34).key().into(),
        ),
        (
            json!({"coppockCurve": {"wmaPeriod": 10, "longRoc": 14, "shortRoc": 11}}),
            coppock_curve(14, 11, 10).key().into(),
        ),
        (
            json!({"parabolicSar": {"step": 0.02, "max": 0.2}}),
            parabolic_sar(0.02, 0.2).key().into(),
        ),
        (
            json!({"balanceOfPower": {}}),
            balance_of_power(None).key().into(),
        ),
        (with("macd", &macd_p, "line"), m.line().key().into()),
        (with("macd", &macd_p, "signal"), m.signal().key().into()),
        (
            with("macd", &macd_p, "histogram"),
            m.histogram().key().into(),
        ),
        (
            with("bollingerBands", &boll_p, "upper"),
            b.upper().key().into(),
        ),
        (
            with("bollingerBands", &boll_p, "middle"),
            b.middle().key().into(),
        ),
        (
            with("bollingerBands", &boll_p, "lower"),
            b.lower().key().into(),
        ),
        (
            with("keltnerChannels", &kelt_p, "upper"),
            k.upper().key().into(),
        ),
        (
            with("keltnerChannels", &kelt_p, "middle"),
            k.middle().key().into(),
        ),
        (
            with("keltnerChannels", &kelt_p, "lower"),
            k.lower().key().into(),
        ),
        (
            with("donchianChannels", &json!({"period": 20}), "upper"),
            d.upper().key().into(),
        ),
        (
            with("donchianChannels", &json!({"period": 20}), "middle"),
            d.middle().key().into(),
        ),
        (
            with("donchianChannels", &json!({"period": 20}), "lower"),
            d.lower().key().into(),
        ),
        (with("stochastic", &stoch_p, "k"), s.k().key().into()),
        (with("stochastic", &stoch_p, "d"), s.d().key().into()),
        (with("stochasticRsi", &srsi_p, "k"), sr.k().key().into()),
        (with("stochasticRsi", &srsi_p, "d"), sr.d().key().into()),
        (
            with(
                "supertrend",
                &json!({"period": 10, "multiplier": 3}),
                "value",
            ),
            st.value().key().into(),
        ),
        (
            with(
                "supertrend",
                &json!({"period": 10, "multiplier": 3}),
                "isUptrend",
            ),
            st.is_uptrend().key().into(),
        ),
        (
            with("aroon", &json!({"period": 25}), "up"),
            a.up().key().into(),
        ),
        (
            with("aroon", &json!({"period": 25}), "down"),
            a.down().key().into(),
        ),
        (
            with("elderRay", &json!({"period": 13}), "bullPower"),
            e.bull_power().key().into(),
        ),
        (
            with("elderRay", &json!({"period": 13}), "bearPower"),
            e.bear_power().key().into(),
        ),
        (
            with("ichimoku", &json!({}), "conversionLine"),
            i.conversion_line().key().into(),
        ),
        (
            with("ichimoku", &json!({}), "baseLine"),
            i.base_line().key().into(),
        ),
        (
            with("ichimoku", &json!({}), "leadingSpanA"),
            i.leading_span_a().key().into(),
        ),
        (
            with("ichimoku", &json!({}), "leadingSpanB"),
            i.leading_span_b().key().into(),
        ),
        (
            with("ichimoku", &json!({}), "laggingSpan"),
            i.lagging_span().key().into(),
        ),
    ]
}

#[test]
fn every_table_row_round_trips_and_keys_match_constructors() {
    let mut named: Vec<String> = Vec::new();
    for (name, key) in bare_rows() {
        named.push(name.to_string());
        let reference = json!(name);
        assert_eq!(canonical_ref(&reference), reference);
        assert_eq!(ref_key(&reference), key);
    }
    for (name, key) in period_rows() {
        named.push(name.to_string());
        let reference = json!({ name: 20 });
        assert_eq!(canonical_ref(&reference), reference);
        assert_eq!(ref_key(&reference), key);
    }
    for (reference, key) in object_rows() {
        let canonical = canonical_ref(&reference);
        assert_eq!(canonical_ref(&canonical), canonical);
        assert_eq!(ref_key(&reference), key);
        named.extend(reference.as_object().unwrap().keys().cloned());
    }
    for def in REFS {
        assert!(
            named.iter().any(|n| n == def.name),
            "{} has no round-trip row",
            def.name
        );
    }
}

#[test]
fn spellings_of_one_strategy_canonicalize_identically() {
    let pairs = [
        (json!({"sma": 20}), json!({"sma": {"period": 20}})),
        (json!("price"), json!("close")),
        (json!("balanceOfPower"), json!({"balanceOfPower": {}})),
        (
            json!({"balanceOfPower": 14}),
            json!({"balanceOfPower": {"period": 14}}),
        ),
        (
            json!({"add": ["close", 30.0]}),
            json!({"add": ["close", 30]}),
        ),
        (
            json!({"ichimoku": {"output": "baseLine"}}),
            json!({"ichimoku": {"conversion": 9, "base": 26, "lagging": 26, "displacement": 26, "output": "baseLine"}}),
        ),
        (
            json!({"macd": {"output": "line", "signal": 9, "slow": 26, "fast": 12}}),
            json!({"macd": {"fast": 12.0, "slow": 26, "signal": 9, "output": "line"}}),
        ),
    ];
    for (a, b) in pairs {
        assert_eq!(canonical_ref(&a), canonical_ref(&b), "{a} vs {b}");
    }
    let named = StrategySpec::from_value(json!({
        "name": "Custom Strategy", "entry": {"above": ["close", 1]}, "exit": {"below": ["close", 1]}
    }))
    .unwrap();
    let unnamed = StrategySpec::from_value(
        json!({"entry": {"above": ["price", 1.0]}, "exit": {"below": ["close", 1]}}),
    )
    .unwrap();
    assert_eq!(named.to_value(), unnamed.to_value());
}

#[test]
fn canonical_form_survives_serde_and_reparse() {
    let spec = StrategySpec::from_value(json!({
        "name": "full",
        "entry": {"and": [{"htf": {"interval": "1wk", "region": "jp", "condition": {"above": [{"ema": 10}, {"ema": 30}]}}}, {"not": "hasPosition"}]},
        "exit": {"or": [{"between": {"ref": {"rsi": 14}, "low": 30, "high": 70}}, {"heldForBars": 5}]},
        "short": {"entry": {"equals": {"ref": {"abs": {"sub": ["close", {"sma": 5}]}}, "value": 0, "tolerance": 0.5}}, "exit": {"takeProfit": 0.1}},
        "regimeFilter": {"above": [{"lag": {"of": "close", "bars": 3}}, 0]},
        "warmup": 40
    }))
    .unwrap();

    let text = serde_json::to_string(&spec).unwrap();
    let again: StrategySpec = serde_json::from_str(&text).unwrap();

    assert_eq!(again.to_value(), spec.to_value());
    assert_eq!(spec.to_value()["entry"]["and"][0]["htf"]["region"], "JP");
    assert!(spec.has_short());
    assert_eq!(spec.build().unwrap().warmup_period(), 40);
}

#[test]
fn errors_carry_a_path_and_reason() {
    assert_invalid(
        doc(json!({"and": ["isLong", {"above": ["close", {"sma": 0}]}]})),
        "entry.and[1].above[1].sma",
        "period must be 1..=500",
    );
    assert_invalid(
        doc(json!({"above": ["close", {"sma": 501}]})),
        "entry.above[1].sma",
        "period must be 1..=500",
    );
    assert_invalid(
        doc(json!({"above": ["close", {"sma": {"period": 1.5}}]})),
        "entry.above[1].sma.period",
        "period must be 1..=500",
    );
    assert_invalid(
        doc(json!({"above": ["close", {"lag": {"of": "close", "bars": 501}}]})),
        "entry.above[1].lag.bars",
        "bars must be 1..=500",
    );
    assert_invalid(
        doc(json!({"above": ["close", {"nope": 1}]})),
        "entry.above[1].nope",
        "unknown ref",
    );
    assert_invalid(doc(json!({"nope": 1})), "entry.nope", "unknown condition");
    assert_invalid(doc(json!("nope")), "entry", "unknown condition");
    assert_invalid(
        doc(json!({"above": ["sma", 1]})),
        "entry.above[0]",
        "needs parameters",
    );
    assert_invalid(
        doc(json!({"above": [{"obv": 1}, 1]})),
        "entry.above[0].obv",
        "bare name",
    );
    assert_invalid(
        doc(
            json!({"above": [{"macd": {"fast": 12, "slow": 26, "signal": 9, "output": "line", "x": 1}}, 0]}),
        ),
        "entry.above[0].macd.x",
        "unknown field",
    );
    assert_invalid(
        doc(json!({"above": [{"macd": {"fast": 12, "slow": 26, "signal": 9}}, 0]})),
        "entry.above[0].macd",
        "missing field 'output'",
    );
    assert_invalid(
        doc(json!({"above": [{"macd": {"fast": 12, "slow": 26, "signal": 9, "output": "k"}}, 0]})),
        "entry.above[0].macd.output",
        "line|signal|histogram",
    );
    assert_invalid(
        doc(json!({"above": [{"aroon": 25}, 0]})),
        "entry.above[0].aroon",
        "expected parameters",
    );
    assert_invalid(doc(json!({"and": ["isLong"]})), "entry.and", "at least 2");
    assert_invalid(
        doc(json!({"between": {"ref": "close", "low": 5, "high": 5}})),
        "entry.between",
        "low must be below high",
    );
    assert_invalid(
        doc(json!({"htf": {"interval": "2wk", "condition": "isLong"}})),
        "entry.htf.interval",
        "unknown interval",
    );
    assert_invalid(
        doc(
            json!({"htf": {"interval": "1wk", "condition": {"htf": {"interval": "1mo", "condition": "isLong"}}}}),
        ),
        "entry.htf.condition.htf",
        "cannot nest",
    );
    assert_invalid(
        json!({"entry": {"above": ["close", 1]}}),
        "$",
        "missing field 'exit'",
    );
    assert_invalid(
        json!({"entry": "isLong", "exit": "isLong", "bogus": 1}),
        "bogus",
        "unknown field",
    );
    assert_invalid(
        json!({"entry": "isLong", "exit": "isLong", "warmup": 501}),
        "warmup",
        "warmup must be 0..=500",
    );
}

#[test]
fn exit_rates_out_of_range_are_rejected_by_key() {
    for key in ["stopLoss", "trailingStop"] {
        for rate in [json!(0), json!(-0.05), json!(5), json!(1.0001)] {
            assert_invalid(
                doc(json!({ key: rate })),
                &format!("entry.{key}"),
                &format!("{key} must be greater than 0 and at most 1"),
            );
        }
        assert!(StrategySpec::from_value(doc(json!({ key: 1 }))).is_ok());
    }
    for key in ["takeProfit", "trailingTakeProfit"] {
        for rate in [json!(0), json!(-0.05)] {
            assert_invalid(
                doc(json!({ key: rate })),
                &format!("entry.{key}"),
                &format!("{key} must be finite and greater than 0"),
            );
        }
        assert!(StrategySpec::from_value(doc(json!({ key: 2 }))).is_ok());
    }
}

#[test]
fn limits_reject_with_a_path() {
    let nested_not = (0..13).fold(json!("isLong"), |inner, _| json!({"not": inner}));
    let (path, reason) = invalid(doc(nested_not));
    assert!(path.starts_with("entry.not.not"), "{path}");
    assert!(reason.contains("nested deeper than 12"), "{reason}");

    let flags = vec![json!("isLong"); 97];
    assert_invalid(
        doc(json!({"and": flags})),
        "entry.and[95]",
        "more than 96 nodes",
    );

    let smas: Vec<Value> = (1..=17)
        .map(|p| json!({"above": ["close", {"sma": p}]}))
        .collect();
    assert_invalid(doc(json!({"and": smas})), "$", "17 computed series");

    let weekly = |n: usize| {
        let items: Vec<Value> = (0..n)
            .map(|_| json!({"htf": {"interval": "1wk", "condition": "isLong"}}))
            .collect();
        doc(json!({"or": items}))
    };
    assert!(StrategySpec::from_value(weekly(4)).is_ok());
    assert_invalid(weekly(5), "entry.or[4].htf", "more than 4 htf");

    let long_name = json!({"name": "x".repeat(9000), "entry": "isLong", "exit": "isLong"});
    assert_invalid(long_name, "$", "bytes in canonical form");

    let tight = SpecLimits {
        max_period: 10,
        ..SpecLimits::default()
    };
    let spec = doc(json!({"above": ["close", {"sma": 11}]}));
    assert!(StrategySpec::from_value_with(spec, &tight).is_err());
}

#[test]
fn deep_input_is_rejected_without_overflow() {
    let deep = (0..200).fold(json!("isLong"), |inner, _| json!({"not": inner}));
    assert_invalid(
        doc(deep),
        &format!("entry{}", ".not".repeat(12)),
        "nested deeper",
    );

    let text = format!("{}\"isLong\"{}", "{\"not\":".repeat(200), "}".repeat(200));
    let wrapped = format!("{{\"entry\":{text},\"exit\":\"isLong\"}}");
    assert!(matches!(
        StrategySpec::from_json(&wrapped),
        Err(BacktestError::InvalidSpec { .. })
    ));
}

#[test]
fn rsi_example_trades_like_its_builder_twin() {
    let spec = StrategySpec::from_json(
        r#"{"name":"RSI mean reversion",
            "entry":{"and":[{"crossesBelow":[{"rsi":14},30]},{"above":["close",{"sma":200}]}]},
            "exit":{"or":[{"crossesAbove":[{"rsi":14},70]},{"stopLoss":0.05}]}}"#,
    )
    .unwrap();
    let twin = StrategyBuilder::new("RSI mean reversion")
        .entry(rsi(14).crosses_below(30.0).and(close().above(sma(200))))
        .exit(rsi(14).crosses_above(70.0).or(stop_loss(0.05)))
        .build();

    let candles = daily_candles(900);
    let engine = BacktestEngine::new(BacktestConfig::default());
    assert_same_trades(
        &engine.run("T", &candles, twin).unwrap(),
        &engine.run("T", &candles, spec.build().unwrap()).unwrap(),
    );
}

#[test]
fn channel_breakout_example_trades_like_its_builder_twin() {
    let spec = StrategySpec::from_json(
        r#"{"name":"Channel breakout, weekly trend",
            "entry":{"and":[
              {"above":["close",{"highest":{"of":{"lag":{"of":"close","bars":1}},"bars":20}}]},
              {"htf":{"interval":"1wk","condition":{"above":[{"ema":10},{"ema":30}]}}}]},
            "exit":{"or":[{"below":["close",{"sub":[{"sma":20},{"mul":[{"atr":14},2]}]}]},{"trailingStop":0.08}]},
            "warmup":60}"#,
    )
    .unwrap();
    let twin = StrategyBuilder::new("Channel breakout, weekly trend")
        .entry(
            close()
                .above(close().lag(1).highest(20))
                .and(htf(Interval::OneWeek, ema(10).above(ema(30)))),
        )
        .exit(
            close()
                .below(sma(20).sub(atr(14).mul(2.0)))
                .or(trailing_stop(0.08)),
        )
        .warmup(60)
        .build();

    let candles = daily_candles(900);
    let engine = BacktestEngine::new(BacktestConfig::default());
    assert_same_trades(
        &engine.run("T", &candles, twin).unwrap(),
        &engine.run("T", &candles, spec.build().unwrap()).unwrap(),
    );
}

#[test]
fn built_strategy_reports_the_twin_requirements() {
    let spec = StrategySpec::from_value(json!({
        "entry": {"and": [{"heldForBars": 3}, {"htf": {"interval": "1wk", "condition": {"above": [{"sma": 5}, {"lag": {"of": {"sma": 5}, "bars": 2}}]}}}]},
        "exit": {"trailingStop": 0.1},
    }))
    .unwrap();
    let strategy = spec.build().unwrap();
    let twin = StrategyBuilder::new("Custom Strategy")
        .entry(held_for_bars(3).and(htf(Interval::OneWeek, sma(5).above(sma(5).lag(2)))))
        .exit(trailing_stop(0.1))
        .build();

    assert_eq!(strategy.name(), "Custom Strategy");
    assert!(strategy.tracks_position_extremes());
    assert_eq!(strategy.warmup_period(), twin.warmup_period());
    assert_eq!(
        strategy.htf_requirements().len(),
        twin.htf_requirements().len()
    );
    assert_eq!(
        strategy.custom_indicators().len(),
        twin.custom_indicators().len()
    );
}

fn short_series_doc(def: &RefDef, params: Value, output: Option<&str>) -> Value {
    let reference = match (def.params.is_empty(), output) {
        (true, _) => json!(def.name),
        (false, None) => json!({ def.name: params }),
        (false, Some(out)) => {
            let mut body = params;
            body["output"] = json!(out);
            json!({ def.name: body })
        }
    };
    ref_doc(&reference)
}

fn params_with(def: &RefDef, period_for: impl Fn(usize, usize) -> usize) -> Value {
    let body: serde_json::Map<String, Value> = def
        .params
        .iter()
        .enumerate()
        .filter(|(_, p)| matches!(p.req, Req::Required))
        .map(|(i, p)| {
            let value = match p.kind {
                Kind::Period(min) => json!(period_for(min, i)),
                Kind::Positive => json!(0.01),
                Kind::Finite => json!(0),
            };
            (p.name.to_string(), value)
        })
        .collect();
    Value::Object(body)
}

#[test]
fn every_table_row_runs_without_panicking_at_extreme_parameters() {
    let candles = daily_candles(40);
    let engine = BacktestEngine::new(BacktestConfig::default());
    let count = def_count();
    let shapes: [&dyn Fn(usize, usize) -> usize; 3] =
        [&|min, _| min, &|min, i| min + count - i, &|_, _| 300];
    for def in REFS {
        let outputs: Vec<Option<&str>> = if def.outputs.is_empty() {
            vec![None]
        } else {
            def.outputs.iter().map(|o| Some(*o)).collect()
        };
        for shape in shapes {
            for output in &outputs {
                let doc = short_series_doc(def, params_with(def, shape), *output);
                if let Ok(spec) = StrategySpec::from_value(doc) {
                    let _ = engine.run("T", &candles, spec.build().unwrap());
                }
            }
        }
    }
}

fn def_count() -> usize {
    REFS.iter().map(|d| d.params.len()).max().unwrap_or(0)
}

#[test]
fn cross_parameter_rules_are_reported_with_the_node_path() {
    assert_invalid(
        doc(
            json!({"above": [{"macd": {"fast": 26, "slow": 12, "signal": 9, "output": "line"}}, 0]}),
        ),
        "entry.above[0].macd",
        "fast must be less than slow",
    );
    assert_invalid(
        doc(json!({"above": [{"awesomeOscillator": {"fast": 5, "slow": 5}}, 0]})),
        "entry.above[0].awesomeOscillator",
        "fast must be less than slow",
    );
    assert_invalid(
        doc(json!({"above": [{"hma": 1}, 0]})),
        "entry.above[0].hma",
        "period must be 2..=500",
    );
}

#[test]
fn warmup_accepts_whole_number_floats() {
    let spec =
        StrategySpec::from_value(json!({"entry": "isLong", "exit": "isLong", "warmup": 40.0}))
            .unwrap();
    assert_eq!(spec.to_value()["warmup"], 40);
    assert_invalid(
        json!({"entry": "isLong", "exit": "isLong", "warmup": 1.5}),
        "warmup",
        "warmup must be 0..=500",
    );
}

#[test]
fn windowed_combinator_over_relative_volume_keeps_the_operand_warmup() {
    let spec = StrategySpec::from_value(doc(
        json!({"above": [{"lag": {"of": {"relativeVolume": 20}, "bars": 5}}, 0]}),
    ))
    .unwrap();
    let twin = StrategyBuilder::new("Custom Strategy")
        .entry(relative_volume(20).lag(5).above(0.0))
        .exit(close().below(0.0))
        .build();

    assert_eq!(spec.build().unwrap().warmup_period(), twin.warmup_period());
}

#[test]
fn relaxed_limits_do_not_survive_default_deserialization() {
    let relaxed = SpecLimits {
        max_period: 1000,
        ..SpecLimits::default()
    };
    let spec =
        StrategySpec::from_value_with(doc(json!({"above": ["close", {"sma": 900}]})), &relaxed)
            .unwrap();
    let text = serde_json::to_string(&spec).unwrap();

    assert!(serde_json::from_str::<StrategySpec>(&text).is_err());
    assert!(StrategySpec::from_value_with(serde_json::from_str(&text).unwrap(), &relaxed).is_ok());
}

#[test]
fn version_one_is_accepted_and_optional() {
    let mut versioned = doc(json!({"above": ["close", 0]}));
    versioned["version"] = json!(1);
    assert!(StrategySpec::from_value(versioned).is_ok());
    assert!(StrategySpec::from_value(doc(json!({"above": ["close", 0]}))).is_ok());
}

#[test]
fn any_other_version_is_invalid() {
    for version in [json!(2), json!(0), json!("1")] {
        let mut v = doc(json!({"above": ["close", 0]}));
        v["version"] = version;
        assert_invalid(v, "version", "unsupported version");
    }
}

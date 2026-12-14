//! Name to constructor table for every reference the grammar can name.

use crate::refs::*;

use super::dynamic::DynRef;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Kind {
    Period(usize),
    Positive,
    Finite,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Req {
    Required,
    Default(f64),
    Optional,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Param {
    pub(crate) name: &'static str,
    pub(crate) kind: Kind,
    pub(crate) req: Req,
}

impl Param {
    pub(crate) fn default_value(&self) -> Option<f64> {
        match self.req {
            Req::Default(x) => Some(x),
            Req::Required | Req::Optional => None,
        }
    }
}

const fn period(name: &'static str) -> Param {
    Param {
        name,
        kind: Kind::Period(1),
        req: Req::Required,
    }
}

const fn positive(name: &'static str) -> Param {
    Param {
        name,
        kind: Kind::Positive,
        req: Req::Required,
    }
}

const fn finite(name: &'static str) -> Param {
    Param {
        name,
        kind: Kind::Finite,
        req: Req::Required,
    }
}

const fn period_or(name: &'static str, default: f64) -> Param {
    Param {
        name,
        kind: Kind::Period(1),
        req: Req::Default(default),
    }
}

/// Parameter values in table order. `None` only for an omitted optional
/// parameter.
#[derive(Clone, Debug)]
pub(crate) struct Args(pub(crate) Vec<Option<f64>>);

impl Args {
    fn x(&self, i: usize) -> f64 {
        self.0[i].unwrap_or_default()
    }

    fn n(&self, i: usize) -> usize {
        self.x(i) as usize
    }

    pub(crate) fn is_default(&self, params: &[Param]) -> bool {
        params
            .iter()
            .zip(&self.0)
            .all(|(param, arg)| match param.req {
                Req::Required => false,
                Req::Default(x) => *arg == Some(x),
                Req::Optional => arg.is_none(),
            })
    }
}

#[derive(Debug)]
pub(crate) struct RefDef {
    pub(crate) name: &'static str,
    pub(crate) params: &'static [Param],
    pub(crate) outputs: &'static [&'static str],
    pub(crate) check: Option<fn(&Args) -> Option<&'static str>>,
    pub(crate) build: fn(&Args, usize) -> DynRef,
}

impl RefDef {
    pub(crate) fn takes_no_parameters(&self) -> bool {
        self.params.is_empty() && self.outputs.is_empty()
    }

    pub(crate) fn can_omit_parameters(&self) -> bool {
        self.outputs.is_empty() && self.params.iter().all(|p| !matches!(p.req, Req::Required))
    }
}

fn fast_below_slow(a: &Args) -> Option<&'static str> {
    (a.n(0) >= a.n(1)).then_some("fast must be less than slow")
}

const HMA_PERIOD: &[Param] = &[Param {
    name: "period",
    kind: Kind::Period(2),
    req: Req::Required,
}];

pub(crate) fn find(name: &str) -> Option<&'static RefDef> {
    let name = if name == "price" { "close" } else { name };
    REFS.iter().find(|def| def.name == name)
}

const PERIOD: &[Param] = &[period("period")];

macro_rules! bare {
    ($name:literal, $ctor:path) => {
        RefDef {
            name: $name,
            params: &[],
            outputs: &[],
            check: None,
            build: |_, _| DynRef::new($ctor()),
        }
    };
}

macro_rules! single {
    ($name:literal, $ctor:path) => {
        RefDef {
            name: $name,
            params: PERIOD,
            outputs: &[],
            check: None,
            build: |a, _| DynRef::new($ctor(a.n(0))),
        }
    };
}

pub(crate) static REFS: &[RefDef] = &[
    bare!("close", close),
    bare!("open", open),
    bare!("high", high),
    bare!("low", low),
    bare!("volume", volume),
    bare!("typicalPrice", typical_price),
    bare!("medianPrice", median_price),
    bare!("priceChangeRate", price_change_rate),
    bare!("gapRate", gap_rate),
    bare!("candleRange", candle_range),
    bare!("candleBody", candle_body),
    bare!("isBullish", is_bullish),
    bare!("isBearish", is_bearish),
    bare!("trueRange", true_range),
    bare!("obv", obv),
    bare!("vwap", vwap),
    bare!("accumulationDistribution", accumulation_distribution),
    bare!("chaikinOscillator", chaikin_oscillator),
    single!("sma", sma),
    single!("ema", ema),
    single!("wma", wma),
    single!("dema", dema),
    single!("tema", tema),
    RefDef {
        name: "hma",
        params: HMA_PERIOD,
        outputs: &[],
        check: None,
        build: |a, _| DynRef::new(hma(a.n(0))),
    },
    single!("vwma", vwma),
    single!("mcginleyDynamic", mcginley_dynamic),
    single!("rsi", rsi),
    single!("cci", cci),
    single!("williamsR", williams_r),
    single!("cmo", cmo),
    single!("momentum", momentum),
    single!("roc", roc),
    single!("mfi", mfi),
    single!("adx", adx),
    single!("choppinessIndex", choppiness_index),
    single!("atr", atr),
    single!("cmf", cmf),
    single!("relativeVolume", relative_volume),
    RefDef {
        name: "balanceOfPower",
        params: &[Param {
            name: "period",
            kind: Kind::Period(1),
            req: Req::Optional,
        }],
        outputs: &[],
        check: None,
        build: |a, _| DynRef::new(balance_of_power(a.0[0].map(|p| p as usize))),
    },
    RefDef {
        name: "alma",
        params: &[period("period"), finite("offset"), positive("sigma")],
        outputs: &[],
        check: None,
        build: |a, _| DynRef::new(alma(a.n(0), a.x(1), a.x(2))),
    },
    RefDef {
        name: "awesomeOscillator",
        params: &[period("fast"), period("slow")],
        outputs: &[],
        check: Some(fast_below_slow),
        build: |a, _| DynRef::new(awesome_oscillator(a.n(0), a.n(1))),
    },
    RefDef {
        name: "coppockCurve",
        params: &[period("longRoc"), period("shortRoc"), period("wmaPeriod")],
        outputs: &[],
        check: None,
        build: |a, _| DynRef::new(coppock_curve(a.n(0), a.n(1), a.n(2))),
    },
    RefDef {
        name: "parabolicSar",
        params: &[positive("step"), positive("max")],
        outputs: &[],
        check: None,
        build: |a, _| DynRef::new(parabolic_sar(a.x(0), a.x(1))),
    },
    RefDef {
        name: "macd",
        params: &[period("fast"), period("slow"), period("signal")],
        outputs: &["line", "signal", "histogram"],
        check: Some(fast_below_slow),
        build: |a, o| {
            let m = macd(a.n(0), a.n(1), a.n(2));
            match o {
                0 => DynRef::new(m.line()),
                1 => DynRef::new(m.signal()),
                _ => DynRef::new(m.histogram()),
            }
        },
    },
    RefDef {
        name: "bollingerBands",
        params: &[period("period"), positive("stdDev")],
        outputs: &["upper", "middle", "lower"],
        check: None,
        build: |a, o| {
            let b = bollinger_bands(a.n(0), a.x(1));
            match o {
                0 => DynRef::new(b.upper()),
                1 => DynRef::new(b.middle()),
                _ => DynRef::new(b.lower()),
            }
        },
    },
    RefDef {
        name: "keltnerChannels",
        params: &[
            period("period"),
            period("atrPeriod"),
            positive("multiplier"),
        ],
        outputs: &["upper", "middle", "lower"],
        check: None,
        build: |a, o| {
            let k = keltner_channels(a.n(0), a.n(1), a.x(2));
            match o {
                0 => DynRef::new(k.upper()),
                1 => DynRef::new(k.middle()),
                _ => DynRef::new(k.lower()),
            }
        },
    },
    RefDef {
        name: "donchianChannels",
        params: PERIOD,
        outputs: &["upper", "middle", "lower"],
        check: None,
        build: |a, o| {
            let d = donchian_channels(a.n(0));
            match o {
                0 => DynRef::new(d.upper()),
                1 => DynRef::new(d.middle()),
                _ => DynRef::new(d.lower()),
            }
        },
    },
    RefDef {
        name: "stochastic",
        params: &[period("kPeriod"), period("kSlow"), period("dPeriod")],
        outputs: &["k", "d"],
        check: None,
        build: |a, o| {
            let s = stochastic(a.n(0), a.n(1), a.n(2));
            match o {
                0 => DynRef::new(s.k()),
                _ => DynRef::new(s.d()),
            }
        },
    },
    RefDef {
        name: "stochasticRsi",
        params: &[
            period("rsiPeriod"),
            period("stochPeriod"),
            period("kPeriod"),
            period("dPeriod"),
        ],
        outputs: &["k", "d"],
        check: None,
        build: |a, o| {
            let s = stochastic_rsi(a.n(0), a.n(1), a.n(2), a.n(3));
            match o {
                0 => DynRef::new(s.k()),
                _ => DynRef::new(s.d()),
            }
        },
    },
    RefDef {
        name: "supertrend",
        params: &[period("period"), positive("multiplier")],
        outputs: &["value", "isUptrend"],
        check: None,
        build: |a, o| {
            let s = supertrend(a.n(0), a.x(1));
            match o {
                0 => DynRef::new(s.value()),
                _ => DynRef::new(s.is_uptrend()),
            }
        },
    },
    RefDef {
        name: "aroon",
        params: PERIOD,
        outputs: &["up", "down"],
        check: None,
        build: |a, o| {
            let r = aroon(a.n(0));
            match o {
                0 => DynRef::new(r.up()),
                _ => DynRef::new(r.down()),
            }
        },
    },
    RefDef {
        name: "elderRay",
        params: PERIOD,
        outputs: &["bullPower", "bearPower"],
        check: None,
        build: |a, o| {
            let e = elder_ray(a.n(0));
            match o {
                0 => DynRef::new(e.bull_power()),
                _ => DynRef::new(e.bear_power()),
            }
        },
    },
    RefDef {
        name: "ichimoku",
        params: &[
            period_or("conversion", 9.0),
            period_or("base", 26.0),
            period_or("spanB", 52.0),
            period_or("lagging", 26.0),
            period_or("displacement", 26.0),
        ],
        outputs: &[
            "conversionLine",
            "baseLine",
            "leadingSpanA",
            "leadingSpanB",
            "laggingSpan",
        ],
        check: None,
        build: |a, o| {
            let i = ichimoku(a.n(0), a.n(1), a.n(2), a.n(3), a.n(4));
            match o {
                0 => DynRef::new(i.conversion_line()),
                1 => DynRef::new(i.base_line()),
                2 => DynRef::new(i.leading_span_a()),
                3 => DynRef::new(i.leading_span_b()),
                _ => DynRef::new(i.lagging_span()),
            }
        },
    },
];

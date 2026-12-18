//! The validated tree and its canonical JSON form.

use serde_json::{Map, Value};

use finance_query_types::constants::{Interval, Region};

use super::table::{Args, RefDef};

macro_rules! named_enum {
    ($(#[$meta:meta])* enum $name:ident { $($variant:ident => $text:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug)]
        pub(crate) enum $name {
            $($variant),+
        }

        impl $name {
            const ALL: &[$name] = &[$($name::$variant),+];

            pub(crate) fn name(self) -> &'static str {
                match self {
                    $($name::$variant => $text),+
                }
            }

            pub(crate) fn parse(text: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|v| v.name() == text)
            }
        }
    };
}

named_enum!(enum Arith { Add => "add", Sub => "sub", Mul => "mul", Div => "div" });
named_enum!(enum Window { Lag => "lag", Highest => "highest", Lowest => "lowest" });
named_enum!(enum Compare {
    Above => "above",
    Below => "below",
    CrossesAbove => "crossesAbove",
    CrossesBelow => "crossesBelow",
});
named_enum!(enum Rate {
    StopLoss => "stopLoss",
    TakeProfit => "takeProfit",
    TrailingStop => "trailingStop",
    TrailingTakeProfit => "trailingTakeProfit",
});
named_enum!(enum Flag {
    HasPosition => "hasPosition",
    NoPosition => "noPosition",
    IsLong => "isLong",
    IsShort => "isShort",
    InProfit => "inProfit",
    InLoss => "inLoss",
});

#[derive(Clone, Debug)]
pub(crate) enum RefNode {
    Const(f64),
    Named {
        def: &'static RefDef,
        args: Args,
        output: usize,
    },
    Arith(Arith, Box<RefNode>, Box<RefNode>),
    Abs(Box<RefNode>),
    Window(Window, Box<RefNode>, usize),
}

#[derive(Clone, Debug)]
pub(crate) enum CondNode {
    Compare(Compare, RefNode, RefNode),
    Between {
        of: RefNode,
        low: f64,
        high: f64,
    },
    Equals {
        of: RefNode,
        value: f64,
        tolerance: f64,
    },
    All(Vec<CondNode>),
    Any(Vec<CondNode>),
    Not(Box<CondNode>),
    Rate(Rate, f64),
    HeldForBars(usize),
    Flag(Flag),
    Htf {
        interval: Interval,
        region: Option<Region>,
        condition: Box<CondNode>,
    },
}

#[derive(Clone, Debug)]
pub(crate) struct Tree {
    pub(crate) name: String,
    pub(crate) entry: CondNode,
    pub(crate) exit: CondNode,
    pub(crate) short: Option<(CondNode, CondNode)>,
    pub(crate) regime_filter: Option<CondNode>,
    pub(crate) warmup: Option<usize>,
}

/// Whole numbers become integers so `30` and `30.0` canonicalize alike.
fn number(x: f64) -> Value {
    if x.fract() == 0.0 && x.abs() < 9e15 {
        Value::from(x as i64)
    } else {
        Value::from(x)
    }
}

fn node(key: &str, body: Value) -> Value {
    Value::Object(Map::from_iter([(key.to_string(), body)]))
}

fn pair(left: Value, right: Value) -> Value {
    Value::Array(vec![left, right])
}

impl RefNode {
    pub(crate) fn to_value(&self) -> Value {
        match self {
            Self::Const(x) => number(*x),
            Self::Named { def, args, output } => named_value(def, args, *output),
            Self::Arith(op, left, right) => {
                node(op.name(), pair(left.to_value(), right.to_value()))
            }
            Self::Abs(inner) => node("abs", inner.to_value()),
            Self::Window(kind, of, bars) => {
                let body = Map::from_iter([
                    ("of".to_string(), of.to_value()),
                    ("bars".to_string(), Value::from(*bars)),
                ]);
                node(kind.name(), Value::Object(body))
            }
        }
    }
}

fn named_value(def: &RefDef, args: &Args, output: usize) -> Value {
    if def.outputs.is_empty() && args.is_default(def.params) {
        return Value::from(def.name);
    }
    if def.outputs.is_empty() && def.params.len() == 1 {
        let body = args.0[0].map_or_else(|| Value::Object(Map::new()), number);
        return node(def.name, body);
    }
    let mut body = Map::new();
    for (param, arg) in def.params.iter().zip(&args.0) {
        if let Some(x) = arg {
            body.insert(param.name.to_string(), number(*x));
        }
    }
    if !def.outputs.is_empty() {
        body.insert("output".to_string(), Value::from(def.outputs[output]));
    }
    node(def.name, Value::Object(body))
}

impl CondNode {
    pub(crate) fn to_value(&self) -> Value {
        match self {
            Self::Compare(op, left, right) => {
                node(op.name(), pair(left.to_value(), right.to_value()))
            }
            Self::Between { of, low, high } => node(
                "between",
                fields([
                    ("ref", of.to_value()),
                    ("low", number(*low)),
                    ("high", number(*high)),
                ]),
            ),
            Self::Equals {
                of,
                value,
                tolerance,
            } => node(
                "equals",
                fields([
                    ("ref", of.to_value()),
                    ("value", number(*value)),
                    ("tolerance", number(*tolerance)),
                ]),
            ),
            Self::All(items) => node("and", list(items)),
            Self::Any(items) => node("or", list(items)),
            Self::Not(inner) => node("not", inner.to_value()),
            Self::Rate(kind, rate) => node(kind.name(), number(*rate)),
            Self::HeldForBars(bars) => node("heldForBars", Value::from(*bars)),
            Self::Flag(flag) => Value::from(flag.name()),
            Self::Htf {
                interval,
                region,
                condition,
            } => {
                let mut body = Map::new();
                body.insert("interval".to_string(), Value::from(interval.as_str()));
                body.insert("condition".to_string(), condition.to_value());
                if let Some(region) = region {
                    body.insert("region".to_string(), Value::from(region.region()));
                }
                node("htf", Value::Object(body))
            }
        }
    }
}

fn fields<const N: usize>(entries: [(&str, Value); N]) -> Value {
    Value::Object(
        entries
            .map(|(k, v)| (k.to_string(), v))
            .into_iter()
            .collect(),
    )
}

fn list(items: &[CondNode]) -> Value {
    Value::Array(items.iter().map(CondNode::to_value).collect())
}

impl Tree {
    pub(crate) fn to_value(&self) -> Value {
        let mut body = Map::new();
        body.insert("name".to_string(), Value::from(self.name.as_str()));
        body.insert("entry".to_string(), self.entry.to_value());
        body.insert("exit".to_string(), self.exit.to_value());
        if let Some((entry, exit)) = &self.short {
            let short = fields([("entry", entry.to_value()), ("exit", exit.to_value())]);
            body.insert("short".to_string(), short);
        }
        if let Some(filter) = &self.regime_filter {
            body.insert("regimeFilter".to_string(), filter.to_value());
        }
        if let Some(warmup) = self.warmup {
            body.insert("warmup".to_string(), Value::from(warmup));
        }
        Value::Object(body)
    }
}

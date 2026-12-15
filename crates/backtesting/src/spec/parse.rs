//! Walks a `serde_json::Value` into a [`Tree`], tracking the path and
//! enforcing the limits on the way down.

use serde_json::{Map, Value};

use finance_query_types::constants::{Interval, Region};

use super::SpecLimits;
use super::node::{Arith, Compare, CondNode, Flag, Rate, RefNode, Tree, Window};
use super::table::{self, Args, Kind, Param, RefDef, Req};
use crate::config::{PROFIT_RATE_RANGE, STOP_RATE_RANGE, is_profit_rate, is_stop_rate};
use crate::error::{BacktestError, Result};

const DEFAULT_NAME: &str = "Custom Strategy";
const SPEC_VERSION: u64 = 1;

pub(crate) fn parse(value: &Value, limits: &SpecLimits) -> Result<Tree> {
    Parser {
        limits,
        path: String::new(),
        nodes: 0,
        htfs: 0,
    }
    .tree(value)
}

struct Parser<'a> {
    limits: &'a SpecLimits,
    path: String,
    nodes: usize,
    htfs: usize,
}

impl Parser<'_> {
    fn fail<T>(&self, reason: impl Into<String>) -> Result<T> {
        let path = if self.path.is_empty() {
            "$"
        } else {
            &self.path
        };
        Err(BacktestError::invalid_spec(path, reason))
    }

    fn at<T>(&mut self, key: &str, f: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        let len = self.path.len();
        if len > 0 {
            self.path.push('.');
        }
        self.path.push_str(key);
        let out = f(self);
        self.path.truncate(len);
        out
    }

    fn item<T>(&mut self, index: usize, f: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        let len = self.path.len();
        self.path.push_str(&format!("[{index}]"));
        let out = f(self);
        self.path.truncate(len);
        out
    }

    fn enter(&mut self, depth: usize) -> Result<()> {
        if depth > self.limits.max_depth {
            return self.fail(format!("nested deeper than {}", self.limits.max_depth));
        }
        self.nodes += 1;
        if self.nodes > self.limits.max_nodes {
            return self.fail(format!("more than {} nodes", self.limits.max_nodes));
        }
        Ok(())
    }

    fn object<'v>(&mut self, v: &'v Value, allowed: &[&str]) -> Result<&'v Map<String, Value>> {
        let Value::Object(map) = v else {
            return self.fail("expected an object");
        };
        for key in map.keys() {
            if !allowed.contains(&key.as_str()) {
                return self.at(key, |p| p.fail("unknown field"));
            }
        }
        Ok(map)
    }

    fn field<'v>(&self, map: &'v Map<String, Value>, key: &str) -> Result<&'v Value> {
        match map.get(key) {
            Some(v) => Ok(v),
            None => self.fail(format!("missing field '{key}'")),
        }
    }

    fn single<'v>(&self, v: &'v Value) -> Result<(&'v str, &'v Value)> {
        if let Value::Object(map) = v
            && map.len() == 1
            && let Some((key, body)) = map.iter().next()
        {
            return Ok((key, body));
        }
        self.fail("expected a number, a string, or an object with one key")
    }

    fn array<'v>(&self, v: &'v Value) -> Result<&'v [Value]> {
        match v {
            Value::Array(items) => Ok(items),
            _ => self.fail("expected an array"),
        }
    }

    fn number(&self, v: &Value, name: &str, kind: Kind) -> Result<f64> {
        let Some(x) = v.as_f64() else {
            return self.fail(format!("{name} must be a number"));
        };
        match kind {
            Kind::Finite => Ok(x),
            Kind::Positive if x > 0.0 => Ok(x),
            Kind::Positive => self.fail(format!("{name} must be greater than 0")),
            Kind::Period(min) => {
                let max = self.limits.max_period;
                if x.fract() == 0.0 && (min as f64..=max as f64).contains(&x) {
                    Ok(x)
                } else {
                    self.fail(format!("{name} must be {min}..={max}"))
                }
            }
        }
    }

    fn tree(&mut self, v: &Value) -> Result<Tree> {
        let map = self.object(
            v,
            &[
                "version",
                "name",
                "entry",
                "exit",
                "short",
                "regimeFilter",
                "warmup",
            ],
        )?;
        if let Some(version) = map.get("version")
            && version.as_u64() != Some(SPEC_VERSION)
        {
            return self.at("version", |p| {
                p.fail(format!("unsupported version, expected {SPEC_VERSION}"))
            });
        }
        let name = match map.get("name") {
            None => DEFAULT_NAME.to_string(),
            Some(Value::String(name)) => name.clone(),
            Some(_) => return self.at("name", |p| p.fail("expected a string")),
        };
        let entry = self.condition_field(map, "entry")?;
        let exit = self.condition_field(map, "exit")?;
        let short = match map.get("short") {
            None => None,
            Some(short) => Some(self.at("short", |p| p.short(short))?),
        };
        let regime_filter = match map.get("regimeFilter") {
            None => None,
            Some(_) => Some(self.condition_field(map, "regimeFilter")?),
        };
        let warmup = match map.get("warmup") {
            None => None,
            Some(w) => Some(self.at("warmup", |p| p.warmup(w))?),
        };
        Ok(Tree {
            name,
            entry,
            exit,
            short,
            regime_filter,
            warmup,
        })
    }

    fn condition_field(&mut self, map: &Map<String, Value>, key: &str) -> Result<CondNode> {
        let v = self.field(map, key)?;
        self.at(key, |p| p.condition(v, 1, false))
    }

    fn short(&mut self, v: &Value) -> Result<(CondNode, CondNode)> {
        let map = self.object(v, &["entry", "exit"])?;
        Ok((
            self.condition_field(map, "entry")?,
            self.condition_field(map, "exit")?,
        ))
    }

    fn warmup(&self, v: &Value) -> Result<usize> {
        Ok(self.number(v, "warmup", Kind::Period(0))? as usize)
    }

    fn condition(&mut self, v: &Value, depth: usize, in_htf: bool) -> Result<CondNode> {
        self.enter(depth)?;
        match v {
            Value::String(text) => match Flag::parse(text) {
                Some(flag) => Ok(CondNode::Flag(flag)),
                None => self.fail(format!("unknown condition '{text}'")),
            },
            Value::Object(_) => {
                let (key, body) = self.single(v)?;
                self.at(key, |p| p.condition_body(key, body, depth, in_htf))
            }
            _ => self.fail("expected a condition"),
        }
    }

    fn condition_body(
        &mut self,
        key: &str,
        body: &Value,
        depth: usize,
        in_htf: bool,
    ) -> Result<CondNode> {
        if let Some(op) = Compare::parse(key) {
            let [left, right] = self.operands(body)?;
            return Ok(CondNode::Compare(
                op,
                self.item(0, |p| p.reference(left, depth + 1))?,
                self.item(1, |p| p.reference(right, depth + 1))?,
            ));
        }
        if let Some(kind) = Rate::parse(key) {
            let rate = self.number(body, key, Kind::Finite)?;
            let (valid, range) = match kind {
                Rate::StopLoss | Rate::TrailingStop => (is_stop_rate(rate), STOP_RATE_RANGE),
                Rate::TakeProfit | Rate::TrailingTakeProfit => {
                    (is_profit_rate(rate), PROFIT_RATE_RANGE)
                }
            };
            if !valid {
                return self.fail(format!("{key} {range}"));
            }
            return Ok(CondNode::Rate(kind, rate));
        }
        match key {
            "between" => self.between(body, depth),
            "equals" => self.equals(body, depth),
            "and" => Ok(CondNode::All(self.junction(body, depth, in_htf)?)),
            "or" => Ok(CondNode::Any(self.junction(body, depth, in_htf)?)),
            "not" => Ok(CondNode::Not(Box::new(self.condition(
                body,
                depth + 1,
                in_htf,
            )?))),
            "heldForBars" => Ok(CondNode::HeldForBars(
                self.number(body, "bars", Kind::Period(1))? as usize,
            )),
            "htf" => self.htf(body, depth, in_htf),
            _ => self.fail(format!("unknown condition '{key}'")),
        }
    }

    fn operands<'v>(&self, v: &'v Value) -> Result<[&'v Value; 2]> {
        match self.array(v)? {
            [left, right] => Ok([left, right]),
            _ => self.fail("expected two operands"),
        }
    }

    fn between(&mut self, v: &Value, depth: usize) -> Result<CondNode> {
        let map = self.object(v, &["ref", "low", "high"])?;
        let of = self.reference_field(map, "ref", depth)?;
        let low = self.number_field(map, "low", Kind::Finite)?;
        let high = self.number_field(map, "high", Kind::Finite)?;
        if low >= high {
            return self.fail("low must be below high");
        }
        Ok(CondNode::Between { of, low, high })
    }

    fn equals(&mut self, v: &Value, depth: usize) -> Result<CondNode> {
        let map = self.object(v, &["ref", "value", "tolerance"])?;
        let of = self.reference_field(map, "ref", depth)?;
        let value = self.number_field(map, "value", Kind::Finite)?;
        let tolerance = self.number_field(map, "tolerance", Kind::Finite)?;
        if tolerance < 0.0 {
            return self.at("tolerance", |p| p.fail("tolerance must not be negative"));
        }
        Ok(CondNode::Equals {
            of,
            value,
            tolerance,
        })
    }

    fn reference_field(
        &mut self,
        map: &Map<String, Value>,
        key: &str,
        depth: usize,
    ) -> Result<RefNode> {
        let v = self.field(map, key)?;
        self.at(key, |p| p.reference(v, depth + 1))
    }

    fn number_field(&mut self, map: &Map<String, Value>, key: &str, kind: Kind) -> Result<f64> {
        let v = self.field(map, key)?;
        self.at(key, |p| p.number(v, key, kind))
    }

    fn junction(&mut self, v: &Value, depth: usize, in_htf: bool) -> Result<Vec<CondNode>> {
        let items = self.array(v)?;
        if items.len() < 2 {
            return self.fail("needs at least 2 operands");
        }
        items
            .iter()
            .enumerate()
            .map(|(i, item)| self.item(i, |p| p.condition(item, depth + 1, in_htf)))
            .collect()
    }

    fn htf(&mut self, v: &Value, depth: usize, in_htf: bool) -> Result<CondNode> {
        if in_htf {
            return self.fail("htf cannot nest");
        }
        self.htfs += 1;
        if self.htfs > self.limits.max_htf {
            return self.fail(format!("more than {} htf conditions", self.limits.max_htf));
        }
        let map = self.object(v, &["interval", "condition", "region"])?;
        let interval = self.at("interval", |p| p.interval(p.field(map, "interval")?))?;
        let region = match map.get("region") {
            None => None,
            Some(r) => Some(self.at("region", |p| p.region(r))?),
        };
        let inner = self.field(map, "condition")?;
        let condition = self.at("condition", |p| p.condition(inner, depth + 1, true))?;
        Ok(CondNode::Htf {
            interval,
            region,
            condition: Box::new(condition),
        })
    }

    fn interval(&self, v: &Value) -> Result<Interval> {
        match v.as_str().map(str::parse) {
            Some(Ok(interval)) => Ok(interval),
            _ => self.fail("unknown interval"),
        }
    }

    fn region(&self, v: &Value) -> Result<Region> {
        match v.as_str().map(str::parse) {
            Some(Ok(region)) => Ok(region),
            _ => self.fail("unknown region"),
        }
    }

    fn reference(&mut self, v: &Value, depth: usize) -> Result<RefNode> {
        self.enter(depth)?;
        match v {
            Value::Number(_) => Ok(RefNode::Const(self.number(v, "value", Kind::Finite)?)),
            Value::String(text) => self.bare(text),
            Value::Object(_) => {
                let (key, body) = self.single(v)?;
                self.at(key, |p| p.reference_body(key, body, depth))
            }
            _ => self.fail("expected a reference"),
        }
    }

    fn bare(&self, text: &str) -> Result<RefNode> {
        match table::find(text) {
            Some(def) if def.can_omit_parameters() => Ok(RefNode::Named {
                def,
                args: Args(def.params.iter().map(Param::default_value).collect()),
                output: 0,
            }),
            Some(_) => self.fail(format!("'{text}' needs parameters")),
            None => self.fail(format!("unknown ref '{text}'")),
        }
    }

    fn reference_body(&mut self, key: &str, body: &Value, depth: usize) -> Result<RefNode> {
        if let Some(op) = Arith::parse(key) {
            let [left, right] = self.operands(body)?;
            return Ok(RefNode::Arith(
                op,
                Box::new(self.item(0, |p| p.reference(left, depth + 1))?),
                Box::new(self.item(1, |p| p.reference(right, depth + 1))?),
            ));
        }
        if key == "abs" {
            return Ok(RefNode::Abs(Box::new(self.reference(body, depth + 1)?)));
        }
        if let Some(kind) = Window::parse(key) {
            let map = self.object(body, &["of", "bars"])?;
            let of = self.reference_field(map, "of", depth)?;
            let bars = self.number_field(map, "bars", Kind::Period(1))? as usize;
            return Ok(RefNode::Window(kind, Box::new(of), bars));
        }
        match table::find(key) {
            Some(def) if def.takes_no_parameters() => {
                self.fail("takes no parameters; write the bare name")
            }
            Some(def) => self.named(def, body),
            None => self.fail(format!("unknown ref '{key}'")),
        }
    }

    fn named(&mut self, def: &'static RefDef, body: &Value) -> Result<RefNode> {
        let (args, output) = match body {
            Value::Number(_) if def.params.len() == 1 && def.outputs.is_empty() => {
                let param = &def.params[0];
                (vec![Some(self.number(body, param.name, param.kind)?)], 0)
            }
            Value::Object(_) => self.parameters(def, body)?,
            _ => return self.fail("expected parameters"),
        };
        let args = Args(args);
        if let Some(reason) = def.check.and_then(|check| check(&args)) {
            return self.fail(reason);
        }
        Ok(RefNode::Named { def, args, output })
    }

    fn parameters(&mut self, def: &RefDef, body: &Value) -> Result<(Vec<Option<f64>>, usize)> {
        let mut allowed: Vec<&str> = def.params.iter().map(|p| p.name).collect();
        if !def.outputs.is_empty() {
            allowed.push("output");
        }
        let map = self.object(body, &allowed)?;
        let args = def
            .params
            .iter()
            .map(|param| self.argument(map, param))
            .collect::<Result<_>>()?;
        let output = if def.outputs.is_empty() {
            0
        } else {
            self.output(map, def)?
        };
        Ok((args, output))
    }

    fn argument(&mut self, map: &Map<String, Value>, param: &Param) -> Result<Option<f64>> {
        match (map.get(param.name), param.req) {
            (Some(v), _) => Ok(Some(
                self.at(param.name, |p| p.number(v, param.name, param.kind))?,
            )),
            (None, Req::Required) => self.fail(format!("missing field '{}'", param.name)),
            (None, _) => Ok(param.default_value()),
        }
    }

    fn output(&mut self, map: &Map<String, Value>, def: &RefDef) -> Result<usize> {
        let v = self.field(map, "output")?;
        let choice = v
            .as_str()
            .and_then(|text| def.outputs.iter().position(|o| *o == text));
        match choice {
            Some(index) => Ok(index),
            None => self.at("output", |p| {
                p.fail(format!("output must be one of {}", def.outputs.join("|")))
            }),
        }
    }
}

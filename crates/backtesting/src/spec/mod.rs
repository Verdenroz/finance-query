//! Strategies described as data.
//!
//! A [`StrategySpec`] is a JSON document that mirrors
//! [`StrategyBuilder`](crate::StrategyBuilder): conditions over indicator
//! references, parsed and validated in one pass, then built into the same
//! strategy the builder would produce. See the "Strategies from JSON" section
//! of the backtesting guide for the grammar.
//!
//! ```
//! use finance_query::backtesting::StrategySpec;
//!
//! let spec = StrategySpec::from_json(r#"{
//!     "name": "RSI mean reversion",
//!     "entry": {"and": [{"crossesBelow": [{"rsi": 14}, 30]}, {"above": ["close", {"sma": 200}]}]},
//!     "exit": {"or": [{"crossesAbove": [{"rsi": 14}, 70]}, {"stopLoss": 0.05}]}
//! }"#)?;
//! assert_eq!(spec.name(), "RSI mean reversion");
//! let strategy = spec.build()?;
//! # Ok::<(), finance_query::backtesting::BacktestError>(())
//! ```

mod build;
mod dynamic;
#[cfg(test)]
mod fixtures;
mod node;
mod parse;
mod table;
#[cfg(test)]
mod tests;

use std::collections::HashSet;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::error::{BacktestError, Result};
use crate::strategy::Strategy;
use node::Tree;

/// Bounds a [`StrategySpec`] must fit inside.
///
/// The defaults suit specs written by hand or by an LLM. Raise a field only
/// for callers you trust.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct SpecLimits {
    /// Deepest nesting of conditions and references. Default 12.
    pub max_depth: usize,
    /// Most conditions and references in one spec. Default 96.
    pub max_nodes: usize,
    /// Most distinct computed series: indicators, derived series and higher
    /// timeframe series. Default 16.
    pub max_series: usize,
    /// Largest indicator period, lag, window or warmup. Default 500.
    pub max_period: usize,
    /// Most higher timeframe conditions. Default 4.
    pub max_htf: usize,
    /// Largest canonical JSON form in bytes. Default 8192.
    pub max_bytes: usize,
}

impl Default for SpecLimits {
    fn default() -> Self {
        Self {
            max_depth: 12,
            max_nodes: 96,
            max_series: 16,
            max_period: 500,
            max_htf: 4,
            max_bytes: 8192,
        }
    }
}

/// A validated strategy description.
///
/// Construction is the only validation step: a `StrategySpec` that exists is
/// within its limits and names only known indicators and conditions. The tree
/// is opaque; build strategies in Rust with
/// [`StrategyBuilder`](crate::StrategyBuilder).
///
/// Serializing gives the canonical form, so two spellings of one strategy
/// (`{"sma": 20}` and `{"sma": {"period": 20}}`, `price` and `close`)
/// serialize identically.
///
/// Deserializing always applies [`SpecLimits::default`]. A spec built with
/// relaxed limits through [`from_value_with`](Self::from_value_with) can
/// serialize to text that `serde` then rejects, so trusted callers should
/// read it back with `from_value_with` and the same limits.
#[derive(Clone, Debug)]
pub struct StrategySpec {
    tree: Tree,
}

impl StrategySpec {
    /// Parse and validate a JSON document with the default [`SpecLimits`].
    pub fn from_json(s: &str) -> Result<Self> {
        let value =
            serde_json::from_str(s).map_err(|e| BacktestError::invalid_spec("$", e.to_string()))?;
        Self::from_value(value)
    }

    /// Validate a parsed document with the default [`SpecLimits`].
    pub fn from_value(v: Value) -> Result<Self> {
        Self::from_value_with(v, &SpecLimits::default())
    }

    /// Validate a parsed document against explicit limits.
    pub fn from_value_with(v: Value, limits: &SpecLimits) -> Result<Self> {
        let spec = Self {
            tree: parse::parse(&v, limits)?,
        };
        spec.check_totals(limits)?;
        Ok(spec)
    }

    /// The canonical JSON form.
    pub fn to_value(&self) -> Value {
        self.tree.to_value()
    }

    /// Strategy name, `"Custom Strategy"` when the document gave none.
    pub fn name(&self) -> &str {
        &self.tree.name
    }

    /// Whether the spec defines short entry and exit conditions.
    pub fn has_short(&self) -> bool {
        self.tree.short.is_some()
    }

    /// Build the strategy, ready for [`BacktestEngine::run`](crate::BacktestEngine::run).
    pub fn build(&self) -> Result<Box<dyn Strategy>> {
        Ok(build::strategy(&self.tree))
    }

    fn check_totals(&self, limits: &SpecLimits) -> Result<()> {
        let series = series_count(&*build::strategy(&self.tree));
        if series > limits.max_series {
            return Err(BacktestError::invalid_spec(
                "$",
                format!("{series} computed series, at most {}", limits.max_series),
            ));
        }
        let bytes = self.to_value().to_string().len();
        if bytes > limits.max_bytes {
            return Err(BacktestError::invalid_spec(
                "$",
                format!(
                    "{bytes} bytes in canonical form, at most {}",
                    limits.max_bytes
                ),
            ));
        }
        Ok(())
    }
}

fn series_count(strategy: &dyn Strategy) -> usize {
    let custom: HashSet<String> = strategy
        .custom_indicators()
        .iter()
        .map(|s| s.key().to_string())
        .collect();
    strategy.required_indicators().len() + custom.len() + strategy.htf_requirements().len()
}

impl Serialize for StrategySpec {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        self.to_value().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for StrategySpec {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        Self::from_value(value).map_err(serde::de::Error::custom)
    }
}

//! Portfolio backtest configuration.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::config::BacktestConfig;
use crate::error::{BacktestError, Result};

/// Controls how capital is divided among symbols when opening new positions.
///
/// Every mode sizes a position once, at entry. An open position is never
/// traded back toward its target as prices move or other positions close.
#[non_exhaustive]
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(tag = "type", content = "weights", rename_all = "snake_case")]
pub enum AllocationMode {
    /// Size each trade as the active sizing scheme's fraction of current buying
    /// power (equity times `max_leverage` minus gross exposure), divided by
    /// `max_leverage`.
    ///
    /// With the default fixed-fraction sizing this is `position_size_fraction`
    /// of buying power. New positions are funded from whatever buying power is
    /// left, so profits compound into later entries.
    #[default]
    AvailableCapital,

    /// Divide the initial capital equally among all available position slots.
    ///
    /// Slot count is the smaller of `max_total_positions` and the number of
    /// symbols, or the number of symbols when `max_total_positions` is unset.
    /// The per-slot target is `initial_capital / slots`, scaled by the sizing
    /// scheme's fraction over `position_size_fraction * max_leverage` (no
    /// change under fixed-fraction sizing) and capped by the remaining buying
    /// power (equity times `max_leverage`, minus gross exposure).
    ///
    /// # Important: Anchored to Initial Capital
    ///
    /// The allocation target is anchored to `initial_capital`, not to current
    /// portfolio equity. This has two consequences:
    ///
    /// * Profitable portfolios: profits accumulate as uninvested cash. Each new
    ///   position still receives `initial_capital / slots`. Use [`AvailableCapital`]
    ///   if you want profits to compound into new positions.
    ///
    /// * Sequential positions in the same symbol: each entry (enter, exit, re-enter)
    ///   independently receives the full slot allocation. The `max_total_positions` cap
    ///   controls only *concurrent* open positions, not lifetime capital per symbol.
    ///
    /// [`AvailableCapital`]: AllocationMode::AvailableCapital
    EqualWeight,

    /// Custom per-symbol weight as a fraction of initial capital (0.0 to 1.0).
    ///
    /// Symbols not present in the map receive no allocation.
    /// Weights do not need to sum to 1.0. They can total less (leaving spare cash).
    CustomWeights(HashMap<String, f64>),
}

/// Configuration for multi-symbol portfolio backtesting.
#[non_exhaustive]
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PortfolioConfig {
    /// Shared per-trade settings (commission, slippage, stop-loss, etc.)
    pub base: BacktestConfig,

    /// Maximum fraction of initial capital that can be allocated to a single symbol (0.0 to 1.0).
    ///
    /// `None` = no per-symbol cap (default).
    pub max_symbol_fraction: Option<f64>,

    /// Maximum number of concurrent open positions across all symbols.
    ///
    /// When the limit is reached, new entry signals are rejected until a position
    /// closes. Signals are ranked by strength; ties are broken alphabetically.
    /// `None` = unlimited (default).
    pub max_total_positions: Option<usize>,

    /// Capital allocation strategy when opening new positions.
    ///
    /// Serialized under the key `rebalance`.
    #[serde(rename = "rebalance")]
    pub allocation: AllocationMode,
}

impl PortfolioConfig {
    /// Create a portfolio config wrapping the given single-symbol config.
    pub fn new(base: BacktestConfig) -> Self {
        Self {
            base,
            ..Self::default()
        }
    }

    /// Cap the fraction of initial capital allocated to any single symbol.
    pub fn max_symbol_fraction(mut self, fraction: f64) -> Self {
        self.max_symbol_fraction = Some(fraction);
        self
    }

    /// Limit the number of concurrent open positions across all symbols.
    pub fn max_total_positions(mut self, max: usize) -> Self {
        self.max_total_positions = Some(max);
        self
    }

    /// Set the capital allocation strategy.
    pub fn allocation(mut self, mode: AllocationMode) -> Self {
        self.allocation = mode;
        self
    }

    /// Validate configuration constraints.
    pub fn validate(&self, num_symbols: usize) -> Result<()> {
        self.base.validate()?;

        if let Some(cap) = self.max_symbol_fraction
            && !(0.0..=1.0).contains(&cap)
        {
            return Err(BacktestError::invalid_param(
                "max_symbol_fraction",
                "must be between 0.0 and 1.0",
            ));
        }

        if self.max_total_positions == Some(0) {
            return Err(BacktestError::invalid_param(
                "max_total_positions",
                "must be at least 1",
            ));
        }

        if let AllocationMode::CustomWeights(ref weights) = self.allocation {
            for (sym, &w) in weights {
                if !(0.0..=1.0).contains(&w) {
                    return Err(BacktestError::invalid_param(
                        sym.as_str(),
                        "custom weight must be between 0.0 and 1.0",
                    ));
                }
            }
        }

        if num_symbols == 0 {
            return Err(BacktestError::invalid_param(
                "symbol_data",
                "at least one symbol is required",
            ));
        }

        Ok(())
    }

    /// Compute the notional target for a new position in `symbol`.
    ///
    /// `available` is the portfolio's remaining buying power (equity times
    /// leverage minus gross exposure) and caps the result. `fraction` is the
    /// active sizing scheme's fraction for this entry, at most the risk budget
    /// (`position_size_fraction * max_leverage`); [`AvailableCapital`] applies it to
    /// the unlevered share of buying power, the anchored modes scale their slot
    /// by the fraction's share of the budget (a no-op for `FixedFraction`).
    ///
    /// [`AvailableCapital`]: AllocationMode::AvailableCapital
    pub(crate) fn allocation_target(
        &self,
        symbol: &str,
        available: f64,
        initial_capital: f64,
        num_symbols: usize,
        fraction: f64,
    ) -> f64 {
        let leverage = self.base.max_leverage;
        let budget = self.base.position_size_fraction * leverage;
        let utilization = if budget > 0.0 { fraction / budget } else { 0.0 };
        let base = match &self.allocation {
            AllocationMode::AvailableCapital => available * fraction / leverage,
            AllocationMode::EqualWeight => {
                let slots = self
                    .max_total_positions
                    .unwrap_or(num_symbols)
                    .min(num_symbols)
                    .max(1);
                initial_capital / slots as f64 * utilization
            }
            AllocationMode::CustomWeights(weights) => {
                let weight = weights.get(symbol).copied().unwrap_or(0.0);
                initial_capital * weight * utilization
            }
        };

        // Apply per-symbol cap
        let cap = self
            .max_symbol_fraction
            .map(|fraction| initial_capital * fraction)
            .unwrap_or(f64::MAX);

        base.min(cap).min(available).max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::PositionSizing;

    #[test]
    fn allocation_mode_serializes_snake_case_and_round_trips() {
        for (mode, json) in [
            (
                AllocationMode::AvailableCapital,
                serde_json::json!({"type": "available_capital"}),
            ),
            (
                AllocationMode::EqualWeight,
                serde_json::json!({"type": "equal_weight"}),
            ),
            (
                AllocationMode::CustomWeights(HashMap::from([("AAPL".to_string(), 0.5)])),
                serde_json::json!({"type": "custom_weights", "weights": {"AAPL": 0.5}}),
            ),
        ] {
            assert_eq!(serde_json::to_value(&mode).unwrap(), json);
            let back: AllocationMode = serde_json::from_value(json).unwrap();
            assert_eq!(
                serde_json::to_value(&back).unwrap(),
                serde_json::to_value(&mode).unwrap()
            );
        }
    }

    #[test]
    fn allocation_keeps_the_rebalance_json_key() {
        let config = PortfolioConfig::default().allocation(AllocationMode::EqualWeight);
        let json = serde_json::to_value(&config).unwrap();
        assert_eq!(
            json["rebalance"],
            serde_json::json!({"type": "equal_weight"})
        );
        let back: PortfolioConfig = serde_json::from_value(json).unwrap();
        assert!(matches!(back.allocation, AllocationMode::EqualWeight));
    }

    #[test]
    fn test_default_config_validates() {
        let config = PortfolioConfig::default();
        assert!(config.validate(1).is_ok());
    }

    #[test]
    fn test_levered_financed_and_sized_bases_validate() {
        let with_base = |base: BacktestConfig| PortfolioConfig::new(base).validate(1);

        let levered = BacktestConfig::builder().max_leverage(2.0).build().unwrap();
        assert!(with_base(levered).is_ok());

        let financed = BacktestConfig::builder()
            .short_borrow_rate(0.05)
            .build()
            .unwrap();
        assert!(with_base(financed).is_ok());

        let sized = BacktestConfig::builder()
            .position_sizing(PositionSizing::VolatilityTarget {
                target_vol: 0.01,
                lookback: 20,
            })
            .build()
            .unwrap();
        assert!(with_base(sized).is_ok());

        assert!(with_base(BacktestConfig::default()).is_ok());
    }

    #[test]
    fn test_custom_weights_allocation() {
        let mut weights = HashMap::new();
        weights.insert("AAPL".to_string(), 0.5);
        weights.insert("MSFT".to_string(), 0.3);
        let config = PortfolioConfig::default().allocation(AllocationMode::CustomWeights(weights));

        let target = config.allocation_target("AAPL", 10_000.0, 10_000.0, 2, 1.0);
        assert!((target - 5_000.0).abs() < 0.01);

        // Unknown symbol → 0
        let target_unknown = config.allocation_target("GOOG", 10_000.0, 10_000.0, 2, 1.0);
        assert!((target_unknown - 0.0).abs() < 0.01);
    }

    #[test]
    fn test_max_allocation_cap() {
        let config = PortfolioConfig::default().max_symbol_fraction(0.3);
        // EqualWeight would give 50% for 2 symbols; cap should reduce to 30%
        let config = config
            .allocation(AllocationMode::EqualWeight)
            .max_total_positions(2);
        let target = config.allocation_target("AAPL", 10_000.0, 10_000.0, 2, 1.0);
        assert!((target - 3_000.0).abs() < 0.01, "got {target}");
    }

    #[test]
    fn test_levered_available_capital_target() {
        let base = BacktestConfig::builder().max_leverage(2.0).build().unwrap();
        let config = PortfolioConfig::new(base);
        // Buying power 20k at 2x on 10k equity; full budget fraction 2.0
        // commits the whole levered notional.
        let target = config.allocation_target("AAPL", 20_000.0, 10_000.0, 1, 2.0);
        assert!((target - 20_000.0).abs() < 0.01, "got {target}");
        // A scheme asking half the budget commits half.
        let half = config.allocation_target("AAPL", 20_000.0, 10_000.0, 1, 1.0);
        assert!((half - 10_000.0).abs() < 0.01, "got {half}");
    }

    #[test]
    fn test_validation_zero_symbols() {
        let config = PortfolioConfig::default();
        assert!(config.validate(0).is_err());
    }

    #[test]
    fn test_validation_invalid_cap() {
        let config = PortfolioConfig::default().max_symbol_fraction(1.5);
        assert!(config.validate(1).is_err());
    }
}

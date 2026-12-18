//! GraphQL types for strategy backtesting.
//!
//! These mirror `finance_query::backtesting` and are deserialized from the
//! service layer's cached JSON, so their serde names must match the
//! library's serialization.

use async_graphql::{ComplexObject, Result, SimpleObject};
use serde::Deserialize;

use crate::graphql::pagination::{Page, paginate};
use crate::graphql::types::enums::{GqlInterval, GqlTimeRange};

/// The one place a backtest's default window is defined. REST, GraphQL and the
/// MCP tool all derive theirs from these, so the three cannot drift apart.
pub const BACKTEST_DEFAULT_INTERVAL: GqlInterval = GqlInterval::OneDay;
/// A month of bars says nothing about a strategy, so this is not the chart default.
pub const BACKTEST_DEFAULT_RANGE: GqlTimeRange = GqlTimeRange::OneYear;

/// What a strategy signal asks the engine to do.
#[derive(async_graphql::Enum, Deserialize, Copy, Clone, Eq, PartialEq, Debug)]
#[graphql(rename_items = "snake_case")]
#[serde(rename_all = "snake_case")]
pub enum GqlSignalDirection {
    Long,
    Short,
    Exit,
    Hold,
    ScaleIn,
    ScaleOut,
}

/// Direction of a position.
#[derive(async_graphql::Enum, Deserialize, Copy, Clone, Eq, PartialEq, Debug)]
#[graphql(rename_items = "snake_case")]
#[serde(rename_all = "snake_case")]
pub enum GqlPositionSide {
    Long,
    Short,
}

/// The signal that opened or closed a trade.
///
/// Carries the direction, conviction and context a trade log needs; the
/// engine-side ordering knobs on `finance_query::backtesting::Signal`
/// (order type, bracket overrides, expiry) are inputs, not results.
#[derive(SimpleObject, Deserialize, Debug, Clone)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase")]
pub struct GqlTradeSignal {
    pub direction: GqlSignalDirection,
    pub strength: f64,
    pub timestamp: i64,
    pub price: f64,
    pub reason: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
}

/// Portfolio value at one bar.
#[derive(SimpleObject, Deserialize, Debug, Clone)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase")]
pub struct GqlEquityPoint {
    pub timestamp: i64,
    pub equity: f64,
    pub drawdown: f64,
}

/// One completed round trip.
#[derive(SimpleObject, Deserialize, Debug, Clone)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase")]
pub struct GqlTrade {
    pub side: GqlPositionSide,
    pub entry_timestamp: i64,
    pub exit_timestamp: i64,
    pub entry_price: f64,
    pub exit_price: f64,
    pub quantity: f64,
    pub entry_quantity: f64,
    pub commission: f64,
    pub transaction_tax: f64,
    pub pnl: f64,
    pub net_return: f64,
    pub dividend_income: f64,
    pub unreinvested_dividends: f64,
    pub financing_cost: f64,
    pub entry_signal: GqlTradeSignal,
    pub exit_signal: GqlTradeSignal,
    pub tags: Vec<String>,
    pub is_partial: bool,
    pub scale_sequence: u32,
}

/// Performance summary over the whole run.
#[derive(SimpleObject, Deserialize, Debug, Clone)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase")]
pub struct GqlBacktestMetrics {
    pub total_return: f64,
    pub annualized_return: Option<f64>,
    pub annualized_volatility: Option<f64>,
    pub sharpe_ratio: Option<f64>,
    pub sortino_ratio: Option<f64>,
    pub max_drawdown: f64,
    pub max_drawdown_bars: u32,
    pub win_rate: Option<f64>,
    pub profit_factor: Option<f64>,
    pub avg_trade_return: Option<f64>,
    pub avg_win_return: Option<f64>,
    pub avg_loss_return: Option<f64>,
    pub payoff_ratio: Option<f64>,
    pub avg_trade_duration_secs: Option<f64>,
    pub total_trades: u32,
    pub winning_trades: u32,
    pub losing_trades: u32,
    pub largest_win: Option<f64>,
    pub largest_loss: Option<f64>,
    pub max_consecutive_wins: u32,
    pub max_consecutive_losses: u32,
    pub calmar_ratio: Option<f64>,
    pub total_commission: f64,
    pub total_financing_cost: f64,
    pub long_trades: u32,
    pub short_trades: u32,
    pub total_signals: u32,
    pub executed_signals: u32,
    pub avg_win_duration_secs: Option<f64>,
    pub avg_loss_duration_secs: Option<f64>,
    pub time_in_market: f64,
    pub max_idle_secs: i64,
    pub total_dividend_income: f64,
    pub kelly_criterion: Option<f64>,
    pub sqn: Option<f64>,
    pub expectancy: Option<f64>,
    pub omega_ratio: Option<f64>,
    pub tail_ratio: Option<f64>,
    pub recovery_factor: Option<f64>,
    pub ulcer_index_percent: f64,
    pub martin_ratio: Option<f64>,
}

/// A completed backtest.
#[derive(SimpleObject, Deserialize, Debug, Clone)]
#[graphql(rename_fields = "camelCase", complex)]
#[serde(rename_all = "camelCase")]
pub struct GqlBacktestResult {
    pub symbol: String,
    pub strategy_name: String,
    pub start_timestamp: i64,
    pub end_timestamp: i64,
    pub initial_capital: f64,
    pub final_equity: f64,
    pub max_leverage_used: f64,
    pub metrics: GqlBacktestMetrics,
    #[serde(default)]
    pub diagnostics: Vec<String>,
    #[graphql(skip)]
    #[serde(default)]
    pub equity_curve: Vec<GqlEquityPoint>,
    #[graphql(skip)]
    #[serde(default)]
    pub trades: Vec<GqlTrade>,
}

#[ComplexObject(rename_fields = "camelCase")]
impl GqlBacktestResult {
    /// Portfolio value per bar, oldest first.
    async fn equity_curve(
        &self,
        first: Option<i32>,
        after: Option<String>,
    ) -> Result<Page<GqlEquityPoint>> {
        paginate(&self.equity_curve, first, after).await
    }

    /// Completed round trips, oldest first.
    async fn trades(&self, first: Option<i32>, after: Option<String>) -> Result<Page<GqlTrade>> {
        paginate(&self.trades, first, after).await
    }
}

/// The prebuilt strategies a backtest can run.
#[derive(async_graphql::Enum, Copy, Clone, Eq, PartialEq, Debug)]
pub enum GqlStrategy {
    SmaCrossover,
    RsiReversal,
    MacdSignal,
    BollingerMeanReversion,
    SupertrendFollow,
    DonchianBreakout,
}

impl GqlStrategy {
    pub fn from_id(id: &str) -> Option<Self> {
        [
            Self::SmaCrossover,
            Self::RsiReversal,
            Self::MacdSignal,
            Self::BollingerMeanReversion,
            Self::SupertrendFollow,
            Self::DonchianBreakout,
        ]
        .into_iter()
        .find(|strategy| strategy.as_str() == id)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::SmaCrossover => "sma_crossover",
            Self::RsiReversal => "rsi_reversal",
            Self::MacdSignal => "macd_signal",
            Self::BollingerMeanReversion => "bollinger_mean_reversion",
            Self::SupertrendFollow => "supertrend_follow",
            Self::DonchianBreakout => "donchian_breakout",
        }
    }
}

/// Knobs of a prebuilt strategy. Each falls back to the strategy's own default.
#[derive(async_graphql::InputObject, serde::Serialize, Deserialize, Default, Debug, Clone)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct GqlStrategyParams {
    pub fast_period: Option<u32>,
    pub slow_period: Option<u32>,
    pub period: Option<u32>,
    pub signal_period: Option<u32>,
    pub std_dev: Option<f64>,
    pub multiplier: Option<f64>,
    pub oversold: Option<f64>,
    pub overbought: Option<f64>,
    pub exit_at_middle: Option<bool>,
}

/// A prebuilt strategy and its knobs.
#[derive(async_graphql::InputObject, Debug, Clone)]
#[graphql(rename_fields = "camelCase")]
pub struct GqlStrategyChoice {
    pub id: GqlStrategy,
    #[graphql(default)]
    pub params: GqlStrategyParams,
}

/// Execution settings shared by every strategy. Each falls back to the
/// library default.
#[derive(async_graphql::InputObject, serde::Serialize, Deserialize, Default, Debug, Clone)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct GqlBacktestConfig {
    pub initial_capital: Option<f64>,
    pub commission_rate: Option<f64>,
    pub slippage_rate: Option<f64>,
    pub position_size_fraction: Option<f64>,
    pub allow_short: Option<bool>,
    pub stop_loss_rate: Option<f64>,
    pub take_profit_rate: Option<f64>,
    pub max_leverage: Option<f64>,
    pub maintenance_margin_rate: Option<f64>,
    pub short_borrow_rate: Option<f64>,
    pub margin_interest_rate: Option<f64>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_graphql::{InputType, Name, Value};

    #[test]
    fn enum_values_use_the_library_snake_case_names() {
        assert_eq!(
            GqlSignalDirection::ScaleIn.to_value(),
            Value::Enum(Name::new("scale_in"))
        );
        assert_eq!(
            GqlPositionSide::Long.to_value(),
            Value::Enum(Name::new("long"))
        );
    }

    #[test]
    fn a_direction_the_server_does_not_know_is_an_error_naming_it() {
        let signal = serde_json::json!({
            "direction": "flip", "strength": 1.0, "timestamp": 0, "price": 1.0,
        });
        let err = serde_json::from_value::<GqlTradeSignal>(signal).unwrap_err();
        assert!(err.to_string().contains("flip"), "{err}");
    }
}

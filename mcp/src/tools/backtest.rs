//! `run_backtest` tool: strategy simulation over prebuilt strategies or a JSON strategy spec.
//!
//! Unlike most tools in this crate, this one does not bridge through
//! `FinanceSchema`/GraphQL: it calls the server's shared `simulate` service
//! directly, so the result keeps its typed shape for the hand-rolled
//! pagination below.
//! Pagination for `equity_curve`/`trades` is therefore hand-rolled here
//! rather than reusing the GraphQL `Connection` plumbing in `tools::gql`,
//! but follows the same `{items, pageInfo: {hasNextPage, endCursor}}` shape.

use finance_query::Interval;
use finance_query::backtesting::{BacktestConfig, BacktestResult, Strategy};
use finance_query_server::graphql::types::backtest::{
    BACKTEST_DEFAULT_INTERVAL, BACKTEST_DEFAULT_RANGE, GqlBacktestConfig, GqlStrategy,
    GqlStrategyParams,
};
use finance_query_server::services::backtest::{
    build_config as build_server_config, build_prebuilt as build_server_prebuilt,
    needs_one_strategy, parse_spec, reject_strategy_knobs, simulate,
};
use rmcp::{ErrorData as McpError, model::CallToolResult};
use serde::Serialize;

use crate::error::{invalid_params, lib_err, ser_err};
use crate::tools::RunBacktestParams;
use crate::tools::gql::DEFAULT_MCP_PAGE_SIZE;
use crate::tools::helpers::{parse_interval, parse_range};

const VALID_STRATEGIES: &str = "sma_crossover, rsi_reversal, macd_signal, bollinger_mean_reversion, supertrend_follow, donchian_breakout";

fn build_prebuilt(name: &str, p: &RunBacktestParams) -> Result<Box<dyn Strategy>, McpError> {
    let id = GqlStrategy::from_id(name).ok_or_else(|| {
        invalid_params(format!(
            "Unknown strategy '{name}'. Valid strategies: {VALID_STRATEGIES}"
        ))
    })?;
    let params = GqlStrategyParams {
        fast_period: p.fast_period,
        slow_period: p.slow_period,
        period: p.period,
        signal_period: p.signal_period,
        std_dev: p.std_dev,
        multiplier: p.multiplier,
        oversold: p.oversold,
        overbought: p.overbought,
        exit_at_middle: p.exit_at_middle,
    };
    Ok(build_server_prebuilt(id, &params))
}

fn build_config(
    p: &RunBacktestParams,
    interval: Interval,
    default_short: bool,
) -> Result<BacktestConfig, McpError> {
    let config = GqlBacktestConfig {
        initial_capital: p.initial_capital,
        commission_rate: p.commission_rate,
        slippage_rate: p.slippage_rate,
        position_size_fraction: p.position_size_fraction,
        allow_short: p.allow_short.or(default_short.then_some(true)),
        stop_loss_rate: p.stop_loss_rate,
        take_profit_rate: p.take_profit_rate,
        max_leverage: p.max_leverage,
        maintenance_margin_rate: p.maintenance_margin_rate,
        short_borrow_rate: p.short_borrow_rate,
        margin_interest_rate: p.margin_interest_rate,
    };
    build_server_config(&config, interval).map_err(lib_err)
}

fn strategy_knobs(p: &RunBacktestParams) -> Vec<&'static str> {
    [
        ("fast_period", p.fast_period.is_some()),
        ("slow_period", p.slow_period.is_some()),
        ("period", p.period.is_some()),
        ("signal_period", p.signal_period.is_some()),
        ("std_dev", p.std_dev.is_some()),
        ("multiplier", p.multiplier.is_some()),
        ("oversold", p.oversold.is_some()),
        ("overbought", p.overbought.is_some()),
        ("exit_at_middle", p.exit_at_middle.is_some()),
    ]
    .into_iter()
    .filter_map(|(name, set)| set.then_some(name))
    .collect()
}

/// Some MCP clients send an object-typed argument as its JSON text.
fn spec_value(value: serde_json::Value) -> Result<serde_json::Value, McpError> {
    match value {
        serde_json::Value::String(text) => serde_json::from_str(&text)
            .map_err(|e| invalid_params(format!("`spec` is not valid JSON: {e}"))),
        other => Ok(other),
    }
}

/// The strategy to run and whether it wants shorting on by default.
fn resolve_strategy(p: &RunBacktestParams) -> Result<(Box<dyn Strategy>, bool), McpError> {
    match (p.strategy.as_deref(), p.spec.clone()) {
        (Some(name), None) => Ok((build_prebuilt(name, p)?, false)),
        (None, Some(value)) => {
            let spec = parse_spec(spec_value(value)?).map_err(lib_err)?;
            reject_strategy_knobs(&strategy_knobs(p)).map_err(lib_err)?;
            Ok((spec.build().map_err(lib_err)?, spec.has_short()))
        }
        _ => Err(lib_err(needs_one_strategy())),
    }
}

/// Slice `items` starting at the offset encoded in `cursor` (default 0),
/// returning up to `limit` (default [`DEFAULT_MCP_PAGE_SIZE`]) entries plus
/// a `{hasNextPage, endCursor}` pair. `endCursor` here is simply the next
/// page's start offset as a string: an implementation detail, not a
/// guaranteed encoding, same as every other opaque MCP cursor in this crate.
fn paginate<T: Serialize>(
    items: &[T],
    limit: Option<u32>,
    cursor: Option<&str>,
) -> Result<serde_json::Value, McpError> {
    let start = cursor_offset(cursor)?.min(items.len());
    let page_size = limit.unwrap_or(DEFAULT_MCP_PAGE_SIZE) as usize;
    let end = start.saturating_add(page_size).min(items.len());
    let has_next_page = end < items.len();
    Ok(serde_json::json!({
        "items": items[start..end],
        "pageInfo": {
            "hasNextPage": has_next_page,
            "endCursor": if has_next_page { Some(end.to_string()) } else { None::<String> },
        }
    }))
}

fn cursor_offset(cursor: Option<&str>) -> Result<usize, McpError> {
    cursor
        .map(str::parse::<usize>)
        .transpose()
        .map_err(|e| invalid_params(format!("Invalid cursor: {e}")))
        .map(Option::unwrap_or_default)
}

/// Rejected before the backtest runs. A zero limit would return an empty page
/// whose cursor points back at itself.
fn check_page_limits(p: &RunBacktestParams) -> Result<(), McpError> {
    cursor_offset(p.equity_cursor.as_deref())?;
    cursor_offset(p.trades_cursor.as_deref())?;
    for (name, limit) in [
        ("equity_limit", p.equity_limit),
        ("trades_limit", p.trades_limit),
    ] {
        if limit == Some(0) {
            return Err(invalid_params(format!("{name} must be at least 1")));
        }
    }
    Ok(())
}

fn build_response(
    result: &BacktestResult,
    p: &RunBacktestParams,
) -> Result<serde_json::Value, McpError> {
    Ok(serde_json::json!({
        "symbol": result.symbol,
        "strategyName": result.strategy_name,
        "startTimestamp": result.start_timestamp,
        "endTimestamp": result.end_timestamp,
        "initialCapital": result.initial_capital,
        "finalEquity": result.final_equity,
        "maxLeverageUsed": result.max_leverage_used,
        "metrics": result.metrics,
        "equityCurve": paginate(&result.equity_curve, p.equity_limit, p.equity_cursor.as_deref())?,
        "trades": paginate(&result.trades, p.trades_limit, p.trades_cursor.as_deref())?,
        "openPosition": result.open_position,
        "diagnostics": result.diagnostics,
    }))
}

pub async fn run_backtest(p: RunBacktestParams) -> Result<CallToolResult, McpError> {
    check_page_limits(&p)?;
    let interval = parse_interval(
        p.interval
            .as_deref()
            .unwrap_or(BACKTEST_DEFAULT_INTERVAL.as_str()),
    )?;
    let range = parse_range(
        p.range
            .as_deref()
            .unwrap_or(BACKTEST_DEFAULT_RANGE.as_str()),
    )?;
    let (strategy, default_short) = resolve_strategy(&p)?;
    let config = build_config(&p, interval, default_short)?;

    let result = simulate(&p.symbol, strategy, interval, range, config)
        .await
        .map_err(lib_err)?
        .result;

    let response = build_response(&result, &p)?;
    Ok(CallToolResult::success(vec![
        rmcp::model::ContentBlock::text(serde_json::to_string(&response).map_err(ser_err)?),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shared_defaults_survive_their_string_form() {
        assert_eq!(
            parse_range(BACKTEST_DEFAULT_RANGE.as_str()).unwrap(),
            BACKTEST_DEFAULT_RANGE.into()
        );
        assert_eq!(
            parse_interval(BACKTEST_DEFAULT_INTERVAL.as_str()).unwrap(),
            BACKTEST_DEFAULT_INTERVAL.into()
        );
    }

    fn base_params(strategy: &str) -> RunBacktestParams {
        RunBacktestParams {
            symbol: "AAPL".to_string(),
            strategy: Some(strategy.to_string()),
            spec: None,
            interval: None,
            range: None,
            fast_period: None,
            slow_period: None,
            period: None,
            signal_period: None,
            std_dev: None,
            multiplier: None,
            oversold: None,
            overbought: None,
            exit_at_middle: None,
            initial_capital: None,
            commission_rate: None,
            slippage_rate: None,
            position_size_fraction: None,
            allow_short: None,
            stop_loss_rate: None,
            take_profit_rate: None,
            equity_limit: None,
            equity_cursor: None,
            trades_limit: None,
            trades_cursor: None,
            max_leverage: None,
            maintenance_margin_rate: None,
            short_borrow_rate: None,
            margin_interest_rate: None,
        }
    }

    #[test]
    fn build_strategy_accepts_every_valid_name() {
        for name in [
            "sma_crossover",
            "rsi_reversal",
            "macd_signal",
            "bollinger_mean_reversion",
            "supertrend_follow",
            "donchian_breakout",
        ] {
            let p = base_params(name);
            assert!(
                build_prebuilt(name, &p).is_ok(),
                "strategy {name} should build"
            );
        }
    }

    #[test]
    fn build_strategy_rejects_unknown_name() {
        let p = base_params("not_a_real_strategy");
        let err = build_prebuilt("not_a_real_strategy", &p);
        assert!(err.is_err());
    }

    #[test]
    fn build_strategy_uses_custom_periods() {
        let mut p = base_params("sma_crossover");
        p.fast_period = Some(5);
        p.slow_period = Some(15);
        let strategy = build_prebuilt("sma_crossover", &p).unwrap();
        assert_eq!(strategy.required_indicators().len(), 2);
    }

    #[test]
    fn build_config_defaults_match_library_defaults() {
        let p = base_params("sma_crossover");
        let config = build_config(&p, Interval::OneDay, false).unwrap();
        let default = BacktestConfig::default();
        assert_eq!(config.initial_capital, default.initial_capital);
        assert_eq!(config.commission_rate, default.commission_rate);
        assert_eq!(
            config.position_size_fraction,
            default.position_size_fraction
        );
        assert_eq!(config.max_leverage, default.max_leverage);
        assert_eq!(
            config.maintenance_margin_rate,
            default.maintenance_margin_rate
        );
        assert_eq!(config.short_borrow_rate, default.short_borrow_rate);
        assert_eq!(config.margin_interest_rate, default.margin_interest_rate);
        assert!(config.stop_loss_rate.is_none());
    }

    #[test]
    fn build_config_applies_overrides() {
        let mut p = base_params("sma_crossover");
        p.position_size_fraction = Some(0.5);
        p.allow_short = Some(true);
        p.stop_loss_rate = Some(0.05);
        let config = build_config(&p, Interval::OneDay, false).unwrap();
        assert_eq!(config.position_size_fraction, 0.5);
        assert!(config.allow_short);
        assert_eq!(config.stop_loss_rate, Some(0.05));
    }

    #[test]
    fn build_config_applies_margin_overrides() {
        let mut p = base_params("sma_crossover");
        p.max_leverage = Some(2.0);
        p.maintenance_margin_rate = Some(0.3);
        p.short_borrow_rate = Some(0.05);
        p.margin_interest_rate = Some(0.07);
        let config = build_config(&p, Interval::OneDay, false).unwrap();
        assert_eq!(config.max_leverage, 2.0);
        assert_eq!(config.maintenance_margin_rate, 0.3);
        assert_eq!(config.short_borrow_rate, 0.05);
        assert_eq!(config.margin_interest_rate, 0.07);
    }

    #[test]
    fn build_config_prorates_financing_by_the_bar_interval() {
        let p = base_params("sma_crossover");
        let daily = build_config(&p, Interval::OneDay, false).unwrap();
        let hourly = build_config(&p, Interval::OneHour, false).unwrap();
        assert_eq!(daily.bars_per_year, 252.0);
        assert_eq!(hourly.bars_per_year, 1_764.0);
    }

    #[test]
    fn build_config_rejects_leverage_below_one() {
        let mut p = base_params("sma_crossover");
        p.max_leverage = Some(0.5);
        assert!(build_config(&p, Interval::OneDay, false).is_err());
    }

    fn spec_params(spec: serde_json::Value) -> RunBacktestParams {
        let mut p = base_params("");
        p.strategy = None;
        p.spec = Some(spec);
        p
    }

    fn short_spec() -> serde_json::Value {
        serde_json::json!({
            "entry": {"above": ["close", {"sma": 5}]},
            "exit": {"below": ["close", {"sma": 5}]},
            "short": {
                "entry": {"below": ["close", {"sma": 5}]},
                "exit": {"above": ["close", {"sma": 5}]},
            },
        })
    }

    #[test]
    fn a_spec_resolves_to_a_strategy_that_defaults_shorting_on_when_it_has_short_rules() {
        let (_, short) = resolve_strategy(&spec_params(short_spec())).unwrap();
        assert!(short);
        let long_only = serde_json::json!({
            "entry": {"above": ["close", 1]},
            "exit": {"below": ["close", 1]},
        });
        let (_, short) = resolve_strategy(&spec_params(long_only)).unwrap();
        assert!(!short);
    }

    #[test]
    fn naming_both_or_neither_is_invalid_params() {
        let mut both = spec_params(short_spec());
        both.strategy = Some("sma_crossover".to_string());
        let mut neither = spec_params(short_spec());
        neither.spec = None;
        for p in [both, neither] {
            let err = resolve_strategy(&p).err().unwrap();
            assert_eq!(err.code, rmcp::model::ErrorCode::INVALID_PARAMS);
        }
    }

    #[test]
    fn an_invalid_spec_is_invalid_params_naming_the_path() {
        let spec = serde_json::json!({"entry": {"above": ["close", {"nope": 1}]}, "exit": {"stopLoss": 0.05}});
        let err = resolve_strategy(&spec_params(spec)).err().unwrap();
        assert_eq!(err.code, rmcp::model::ErrorCode::INVALID_PARAMS);
        assert!(err.message.contains("entry"), "{}", err.message);
    }

    #[test]
    fn prebuilt_knobs_are_rejected_with_a_spec_naming_them() {
        let mut p = spec_params(short_spec());
        p.fast_period = Some(5);
        let err = resolve_strategy(&p).err().unwrap();
        assert_eq!(err.code, rmcp::model::ErrorCode::INVALID_PARAMS);
        assert!(err.message.contains("fast_period"), "{}", err.message);
    }

    #[test]
    fn a_spec_sent_as_json_text_is_parsed() {
        let text = serde_json::Value::String(short_spec().to_string());
        let (_, short) = resolve_strategy(&spec_params(text)).unwrap();
        assert!(short);
        let err = resolve_strategy(&spec_params("{nope".into()))
            .err()
            .unwrap();
        assert_eq!(err.code, rmcp::model::ErrorCode::INVALID_PARAMS);
    }

    #[test]
    fn the_spec_schema_is_an_object() {
        let schema = schemars::schema_for!(RunBacktestParams);
        let spec = schema.as_value()["properties"]["spec"].to_string();
        assert!(spec.contains("object"), "{spec}");
    }

    #[test]
    fn a_zero_page_limit_is_rejected() {
        for (name, p) in [
            (
                "equity_limit",
                RunBacktestParams {
                    equity_limit: Some(0),
                    ..base_params("sma_crossover")
                },
            ),
            (
                "trades_limit",
                RunBacktestParams {
                    trades_limit: Some(0),
                    ..base_params("sma_crossover")
                },
            ),
        ] {
            let err = check_page_limits(&p).unwrap_err();
            assert!(err.message.contains(name), "{}", err.message);
        }
        assert!(check_page_limits(&base_params("sma_crossover")).is_ok());
    }

    #[test]
    fn paginate_defaults_to_first_page_with_default_size() {
        let items: Vec<i32> = (0..30).collect();
        let page = paginate(&items, None, None).unwrap();
        assert_eq!(page["items"].as_array().unwrap().len(), 25);
        assert_eq!(page["pageInfo"]["hasNextPage"], true);
        assert_eq!(page["pageInfo"]["endCursor"], "25");
    }

    #[test]
    fn a_malformed_cursor_is_rejected_before_the_backtest_runs() {
        let p = RunBacktestParams {
            trades_cursor: Some("garbage".into()),
            ..base_params("sma_crossover")
        };
        let err = check_page_limits(&p).unwrap_err();
        assert_eq!(err.code, rmcp::model::ErrorCode::INVALID_PARAMS);
    }

    #[test]
    fn paginate_rejects_a_malformed_cursor() {
        let err = paginate(&[1, 2, 3], Some(1), Some("garbage")).unwrap_err();
        assert_eq!(err.code, rmcp::model::ErrorCode::INVALID_PARAMS);
        assert!(
            err.message.starts_with("Invalid cursor: "),
            "{}",
            err.message
        );
    }

    #[test]
    fn paginate_honors_cursor_and_limit() {
        let items: Vec<i32> = (0..30).collect();
        let page = paginate(&items, Some(10), Some("25")).unwrap();
        let got: Vec<i64> = page["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_i64().unwrap())
            .collect();
        assert_eq!(got, vec![25, 26, 27, 28, 29]);
        assert_eq!(page["pageInfo"]["hasNextPage"], false);
        assert_eq!(page["pageInfo"]["endCursor"], serde_json::Value::Null);
    }
}

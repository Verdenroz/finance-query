# Backtesting

!!! abstract "Cargo Docs"
    [docs.rs/finance-query: backtesting](https://docs.rs/finance-query/latest/finance_query/backtesting/index.html)

!!! tip "Data source"
    Backtesting fetches chart data through your configured [providers](providers/index.md). By default this is Yahoo Finance; build the ticker from a configured `Providers` (`providers.ticker(symbol)`) to use Massive, FMP, or other data sources for backtesting.

Test trading strategies against historical data. The backtesting engine provides pre-built strategies, a custom strategy builder, ensemble composition, parameter optimization, walk-forward validation, Monte Carlo simulation, and portfolio-level backtesting.

## Enable feature

Backtesting requires the `backtesting` feature (which depends on `indicators`):

```toml
[dependencies]
finance-query = { version = "4.0.0-rc.4", features = ["backtesting"] }
```

## Pre-built strategies

### SMA crossover

<!-- soothfast:bind finance_query::backtesting::strategy::prebuilt::SmaCrossover -->
Dual Simple Moving Average crossover: long when the fast SMA crosses above the slow SMA, flat (or short) when it crosses back below.
<!-- /soothfast:bind -->

```rust no_run feature=backtesting covers=finance_query::backtesting::strategy::prebuilt::SmaCrossover
use finance_query::backtesting::SmaCrossover;
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let result = ticker.backtest(
        SmaCrossover::new(10, 20),  // fast=10, slow=20
        Interval::OneDay,
        TimeRange::OneYear,
        None,
    ).await?;

    println!("Total Return: {:.2}%", result.metrics.total_return * 100.0);
    println!("Sharpe Ratio: {:.2?}", result.metrics.sharpe_ratio);
    println!("Max Drawdown: {:.2}%", result.metrics.max_drawdown * 100.0);
    Ok(())
}
```

### RSI mean reversion

Reversal strategy using Relative Strength Index:

```rust no_run feature=backtesting
use finance_query::backtesting::RsiReversal;
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;

    let result = ticker.backtest(
        RsiReversal::new(14),  // period (uses default thresholds: 30/70)
        Interval::OneDay,
        TimeRange::OneYear,
        None,
    ).await?;

    // Or with custom thresholds:
    let result = ticker.backtest(
        RsiReversal::new(14).with_thresholds(30.0, 70.0),
        Interval::OneDay,
        TimeRange::OneYear,
        None,
    ).await?;
    Ok(())
}
```

### MACD signal crossover

MACD line crosses signal line:

```rust no_run feature=backtesting
use finance_query::backtesting::MacdSignal;
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let result = ticker.backtest(
        MacdSignal::new(12, 26, 9),  // fast, slow, signal
        Interval::OneDay,
        TimeRange::OneYear,
        None,
    ).await?;
    Ok(())
}
```

### Bollinger band mean reversion

Buy at the lower band and sell at the middle band, or at the upper band with `.exit_at_middle(false)`:

```rust no_run feature=backtesting
use finance_query::backtesting::BollingerMeanReversion;
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let result = ticker.backtest(
        BollingerMeanReversion::new(20, 2.0),  // period, std_dev
        Interval::OneDay,
        TimeRange::OneYear,
        None,
    ).await?;
    Ok(())
}
```

### SuperTrend trend following

Follow trends using ATR-based SuperTrend:

```rust no_run feature=backtesting
use finance_query::backtesting::SupertrendFollow;
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let result = ticker.backtest(
        SupertrendFollow::new(10, 3.0),  // period, multiplier
        Interval::OneDay,
        TimeRange::OneYear,
        None,
    ).await?;
    Ok(())
}
```

### Donchian breakout

Channel breakout strategy:

```rust no_run feature=backtesting
use finance_query::backtesting::DonchianBreakout;
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let result = ticker.backtest(
        DonchianBreakout::new(20),  // lookback period
        Interval::OneDay,
        TimeRange::OneYear,
        None,
    ).await?;
    Ok(())
}
```

## Custom strategies

Build custom strategies with `StrategyBuilder`. `entry` and `exit` each take one condition; combine several with `and`, `or` and `not`:

```rust no_run feature=backtesting
use finance_query::backtesting::StrategyBuilder;
use finance_query::backtesting::refs::*;
use finance_query::backtesting::condition::*;
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;

    let strategy = StrategyBuilder::new("RSI Mean Reversion")
        .entry(
            rsi(14)
                .crosses_below(30.0)
                .and(price().above(sma(200)))
        )
        .exit(
            rsi(14)
                .crosses_above(70.0)
                .or(stop_loss(0.05))
        )
        .build();

    let result = ticker.backtest(
        strategy,
        Interval::OneDay,
        TimeRange::OneYear,
        None,
    ).await?;
    Ok(())
}
```

### Regime filter

Suppress entry signals unless a regime condition passes (e.g., only trade in uptrends). Strategy construction is pure, so this example runs as a real test:

```rust feature=backtesting
use finance_query::backtesting::StrategyBuilder;
use finance_query::backtesting::refs::*;
use finance_query::backtesting::condition::*;

let strategy = StrategyBuilder::new("Trend-Filtered RSI")
    .entry(rsi(14).crosses_below(30.0))
    .exit(rsi(14).crosses_above(70.0))
    .regime_filter(price().above(sma(200)))  // only enter if price > SMA(200)
    .build();
```

### Separate short leg

Define independent entry/exit conditions for short positions:

```rust feature=backtesting
use finance_query::backtesting::StrategyBuilder;
use finance_query::backtesting::refs::*;
use finance_query::backtesting::condition::*;

let strategy = StrategyBuilder::new("Long-Short RSI")
    .entry(rsi(14).crosses_below(30.0))           // long entry
    .exit(rsi(14).crosses_above(70.0))            // long exit
    .with_short(
        rsi(14).crosses_above(70.0),              // short entry
        rsi(14).crosses_below(30.0),              // short exit
    )
    .build();
```

### Warmup period

Skip the first N bars before generating signals (useful when indicators need time to stabilize):

```rust feature=backtesting
use finance_query::backtesting::StrategyBuilder;
use finance_query::backtesting::refs::*;
use finance_query::backtesting::condition::*;

let strategy = StrategyBuilder::new("SMA with Warmup")
    .entry(price().crosses_above(sma(200)))
    .exit(price().crosses_below(sma(200)))
    .warmup(200)  // skip the first 199 bars
    .build();
```

## Configuration

Customize backtesting behavior with `BacktestConfig`. Passing `None` to `Ticker::backtest`, `Ticker::backtest_with_benchmark` or `Tickers::backtest` uses the default config with `bars_per_year` set from the interval and the calendar the symbol trades, read from its chart's instrument type (a chart whose provider does not report one, such as Alpha Vantage or FMP, uses the exchange calendar): 252 days of 6.5 hours for exchange-traded symbols (1764 for `Interval::OneHour`, since a session's partial last hour is a bar, 252 for `Interval::OneDay`, 50.4 for `Interval::FiveDays`), 252 days of 23 hours for futures and commodities (5796 for `Interval::OneHour`), 260 days of 24 hours for currency pairs and 365 days of 24 hours for crypto (8760 for `Interval::OneHour`). `Tickers::backtest` annualises each symbol's metrics and short borrow fee on that symbol's calendar, and the portfolio metrics and margin interest, which step through the union of every symbol's bars, on the calendar the symbols share. Across calendars they use the rate of that union over its calendar span, since sessions opening at 14:30 UTC fall between crypto bars stamped at midnight (about 626 a year for daily stocks with daily crypto), or the densest calendar when the span is under four weeks or every bar falls on one symbol's timestamps. A config you pass keeps its `bars_per_year` as given, so set it to match the interval and calendar when you build one. `bars_per_year` annualises Sharpe, Sortino and, unless `benchmark_bars_per_year` is set, the benchmark metrics, and turns the annual risk-free, borrow and margin rates into per-bar rates. `annualized_return` does not use it: it compounds the total return over the calendar time between the first and last bars, `(1 + total_return)^(1 / years) - 1` with `years` in 365.25-day years. A run shorter than a year is extrapolated by the same formula, so +5% over one month reports about +79.6%, and `calmar_ratio` and `martin_ratio` scale with it. The `by_year` and `by_month` breakdowns leave those three fields `None` for a slice shorter than half a year.

<!-- soothfast:bind finance_query::backtesting::BacktestConfig -->

```rust no_run feature=backtesting covers=finance_query::backtesting::BacktestConfig
use finance_query::backtesting::{BacktestConfig, PositionSizing, SmaCrossover};
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = BacktestConfig::builder()
        .initial_capital(50_000.0)
        .commission_rate(0.001)          // 0.1% per trade
        .commission(1.0)                // $1 flat fee per trade
        .slippage_rate(0.0005)           // 0.05% slippage
        .spread_rate(0.0002)             // 0.02% bid-ask spread (half each side)
        .transaction_tax_rate(0.005)     // 0.5% stamp duty on buys
        .stop_loss_rate(0.05)            // 5% global stop-loss
        .take_profit_rate(0.15)          // 15% global take-profit
        .trailing_stop_rate(0.03)        // 3% trailing stop
        .allow_short(true)
        .position_size_fraction(0.5)         // use 50% of capital per trade
        .bars_per_year(252.0)           // Sharpe/Sortino annualisation; 365.0 for 24/7 daily bars
        .risk_free_rate(0.04)           // 4% annual risk-free rate
        .reinvest_dividends(true)
        .close_at_end(true)             // close open positions at final bar
        .max_leverage(2.0)              // up to 2x gross exposure
        .maintenance_margin_rate(0.25)   // liquidate below 25% of exposure
        .margin_interest_rate(0.06)     // 6% annual on the margin loan
        .short_borrow_rate(0.03)        // 3% annual to borrow shares
        .position_sizing(PositionSizing::FixedFraction)
        .build()?;

    let ticker = Ticker::new("AAPL").await?;
    let result = ticker.backtest(
        SmaCrossover::new(10, 20),
        Interval::OneDay,
        TimeRange::OneYear,
        Some(config),
    ).await?;
    Ok(())
}
```

<!-- /soothfast:bind -->

### Zero-cost config

`BacktestConfig::zero_cost()` sets commission, slippage, spread and transaction tax to zero, for frictionless comparisons:

```rust feature=backtesting
use finance_query::backtesting::BacktestConfig;

let config = BacktestConfig::zero_cost();
```

### Custom commission function

Replace flat + percentage commission with a custom function:

```rust feature=backtesting
use finance_query::backtesting::BacktestConfig;

let config = BacktestConfig::builder()
    .initial_capital(10_000.0)
    .commission_fn(|size, price| {
        // Example: tiered commission
        let value = size * price;
        if value < 1_000.0 { 1.0 } else { value * 0.0005 }
    })
    .build()
    .unwrap();
```

### Margin and leverage

`max_leverage` raises the ceiling on gross exposure from the default `1.0` (a cash
account) to a multiple of equity. The shortfall is a margin loan with its own
costs: `margin_interest_rate` accrues on the debit cash balance and
`short_borrow_rate` accrues on the value of borrowed shares, both prorated by
`bars_per_year`. With both left at `0.0`, every leveraged result is overstated.

When equity falls below `maintenance_margin_rate` of gross exposure the engine
liquidates the position at that bar's close and tags the exit `"Margin call"`.
A stop-loss or take-profit on the same bar wins, since those fill intrabar and
the maintenance check is measured on the close. Shorts are checked at every
leverage, `1.0` included: a short's exposure grows as price rises while its
equity falls, so it can breach the floor without a margin loan. An unlevered
long cannot, and is not checked.

`max_leverage` at or above `1.0 / maintenance_margin_rate` is rejected: a full-size
entry at that ratio is liquidated on the bar after it opens. With
`allow_short` enabled the same rejection applies at any leverage, `1.0`
included, since shorts are always maintenance-checked.

```rust feature=backtesting
use finance_query::backtesting::{BacktestConfig, BacktestEngine, SmaCrossover};

let config = BacktestConfig::builder()
    .initial_capital(10_000.0)
    .max_leverage(2.0)
    .maintenance_margin_rate(0.25)
    .margin_interest_rate(0.06)
    .build()
    .unwrap();

let engine = BacktestEngine::new(config);
let _ = engine.run("AAPL", &[], SmaCrossover::new(10, 20));
```

Each trade carries its share of the bill on `Trade::financing_cost`, already
subtracted from `Trade::pnl`, and the run totals it as
`PerformanceMetrics::total_financing_cost`, including what a position left open
at the end has accrued. Doubling leverage doubles gross P&L
but pays borrowing costs out of it, so a thin edge can turn negative after
costs.

`BacktestResult::max_leverage_used` reports the leverage a run reached, which
can be below what it was allowed. It is the peak gross-exposure-to-equity ratio
across the run, the ratio a margin call is measured against. A strategy configured
for 3x that never exceeds 1.4x has headroom it does not use. Per-symbol
results from a portfolio backtest measure the same ratio against portfolio
equity, since their entries draw on the shared cash pool.

### Position sizing schemes

`position_size_fraction` is the risk budget (`position_size_fraction * max_leverage`
when levered): every scheme sizes at or below it, so switching schemes can
reduce exposure but cannot exceed what you authorized. Leverage raises that
ceiling and does not multiply what a scheme asked for, so `risk_fraction: 0.02`
still risks 2% of equity at the stop at 3x. A scheme that cannot compute its input falls back
to the budget itself.

| Scheme | Sizes by | Needs |
|--------|----------|-------|
| `FixedFraction` (default) | `position_size_fraction` of equity | nothing |
| `atr(risk_fraction, atr_period, atr_multiple)` | risk over an ATR-derived stop distance | `atr_period` bars |
| `volatility_target(target_vol, lookback)` | inverse of realized volatility | `lookback` bars |
| `fractional_kelly(kelly_fraction, lookback_trades)` | a fraction of the Kelly bet from recent trades | closed trades |

`Atr` and `VolatilityTarget` extend the run's warmup so an early entry cannot
silently fall back to the budget. `FractionalKelly` measures closed trades
instead of bars, so it cannot; it falls back until its window holds both a win and a
loss. Partial closes from `Signal::scale_out` count once with their entry, not as
separate observations.

```rust feature=backtesting
use finance_query::backtesting::{BacktestConfig, PositionSizing};

let config = BacktestConfig::builder()
    .position_size_fraction(0.5)         // never commit more than 50% of equity
    .position_sizing(PositionSizing::atr(
        0.02,                            // risk_fraction: 2% of equity per trade
        14,                              // atr_period
        2.0,                             // atr_multiple: stop sits 2 ATRs from entry
    ))
    .build()
    .unwrap();
```

Scale-in signals carry an explicit fraction of their own and are not resized by
the active scheme, though they do draw on leveraged buying power.

## Offline backtesting

<!-- soothfast:bind finance_query::backtesting::BacktestEngine -->
`Ticker::backtest` is a thin wrapper: it fetches chart data (and dividends), then hands the candles to `BacktestEngine`. You can drive the engine directly on any candle slice, such as your own database, another provider, or a synthetic series, with no network at all. This example runs as a real test:
<!-- /soothfast:bind -->

```rust capture-output feature=backtesting covers=finance_query::backtesting::BacktestEngine,finance_query::bt_sma_crossover
use finance_query::backtesting::{BacktestConfig, BacktestEngine, SmaCrossover};
use finance_query::{Candle, init};

// Deterministic synthetic candles. `Candle` is #[non_exhaustive] outside
// the crate, so build it with `init!`. With live data: `chart.candles`.
fn synthetic_candles(n: usize) -> Vec<Candle> {
    (0..n)
        .map(|i| {
            let close = 100.0 + (i as f64 / 4.0).sin() * 8.0;
            init!(Candle {
                timestamp: 1_700_000_000_i64 + i as i64 * 86_400,
                open: close,
                high: close + 1.0,
                low: close - 1.0,
                close,
                volume: 1_000_000.0,
                adj_close: Some(close),
                ..Default::default()
            })
        })
        .collect()
}

let config = BacktestConfig::builder()
    .initial_capital(10_000.0)
    .commission_rate(0.001)
    .build()
    .unwrap();

let engine = BacktestEngine::new(config);
let result = engine
    .run("SYNTH", &synthetic_candles(1000), SmaCrossover::new(10, 20))
    .unwrap();

// The oscillating series produces real crossovers and real trades
assert!(result.metrics.total_trades > 0);
println!(
    "{} trades, total return {:.2}%",
    result.metrics.total_trades, result.metrics.total_return * 100.0
);
```

```text soothfast-output
39 trades, total return -99.73%
```

<!-- soothfast:claim finance_query::bt_sma_crossover.perfcnt.instructions < 14000000 -->
The engine is cheap enough to grid-search thousands of parameter combinations in seconds.

## Performance metrics

Access the full set of performance metrics from `result.metrics`:

```rust no_run feature=backtesting
use finance_query::backtesting::SmaCrossover;
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let result = ticker.backtest(SmaCrossover::new(10, 20), Interval::OneDay, TimeRange::OneYear, None).await?;

    // Returns
    println!("Total Return:      {:.2}%", result.metrics.total_return * 100.0);
    println!("Annualized Return: {:.2?}", result.metrics.annualized_return);
    println!("Final Equity:      ${:.2}", result.final_equity);

    // Risk-adjusted
    println!("Volatility:      {:.4?}", result.metrics.annualized_volatility);
    println!("Sharpe Ratio:    {:.2?}", result.metrics.sharpe_ratio);
    println!("Sortino Ratio:   {:.2?}", result.metrics.sortino_ratio);
    println!("Calmar Ratio:    {:.2?}", result.metrics.calmar_ratio);
    println!("Max Drawdown:    {:.2}%", result.metrics.max_drawdown * 100.0);

    // Trade statistics
    println!("Total Trades:    {}", result.metrics.total_trades);
    println!("Winning Trades:  {}", result.metrics.winning_trades);
    println!("Losing Trades:   {}", result.metrics.losing_trades);
    println!("Win Rate:        {:.4?}", result.metrics.win_rate);
    println!("Profit Factor:   {:.2?}", result.metrics.profit_factor);
    println!("Avg Trade:       {:.4?}", result.metrics.avg_trade_return);
    println!("Avg Win:         {:.4?}", result.metrics.avg_win_return);
    println!("Avg Loss:        {:.4?}", result.metrics.avg_loss_return);
    println!("Payoff Ratio:    {:.2?}", result.metrics.payoff_ratio);
    println!("Largest Win:     {:.2?}", result.metrics.largest_win);
    println!("Largest Loss:    {:.2?}", result.metrics.largest_loss);
    println!("Max Consec. Wins:   {}", result.metrics.max_consecutive_wins);
    println!("Max Consec. Losses: {}", result.metrics.max_consecutive_losses);

    // Position breakdown
    println!("Long Trades:  {}", result.metrics.long_trades);
    println!("Short Trades: {}", result.metrics.short_trades);
    println!("Time in Market: {:.1}%", result.metrics.time_in_market * 100.0);

    // Signal execution
    println!("Total Signals:    {}", result.metrics.total_signals);
    println!("Executed Signals: {}", result.metrics.executed_signals);
    println!("Total Commission: ${:.2}", result.metrics.total_commission);
    println!("Financing Cost:   ${:.2}", result.metrics.total_financing_cost);
    println!("Dividend Income:  ${:.2}", result.metrics.total_dividend_income);

    // Advanced statistics
    println!("Kelly Criterion: {:.2?}", result.metrics.kelly_criterion);
    println!("SQN:             {:.2?}", result.metrics.sqn);
    println!("Expectancy:      {:.2?}", result.metrics.expectancy);
    println!("Omega Ratio:     {:.2?}", result.metrics.omega_ratio);
    println!("Tail Ratio:      {:.2?}", result.metrics.tail_ratio);
    println!("Recovery Factor: {:.2?}", result.metrics.recovery_factor);
    println!("Ulcer Index:     {:.2}", result.metrics.ulcer_index_percent);
    println!("Martin Ratio:    {:.2?}", result.metrics.martin_ratio);
    Ok(())
}
```

`annualized_return`, `annualized_volatility`, `sharpe_ratio`, `sortino_ratio`, `calmar_ratio`, `profit_factor`, `payoff_ratio`, `kelly_criterion`, `sqn`, `omega_ratio`, `tail_ratio`, `recovery_factor` and `martin_ratio` are `None` (`null` in JSON and in frames) when they have no finite value. That happens when a ratio's denominator is zero (no volatility, no downside, no drawdown, a zero Ulcer Index, no losing trade, no losing bar, a zero 5th-percentile trade return, identical trade returns), when there are too few points (fewer than 2 returns for volatility, Sharpe and Sortino, fewer than 2 trades for `sqn` and `tail_ratio`, fewer than 2 equity points for `annualized_return`), when `annualized_return` overflows `f64` (a large gain over a very short span, such as 20% in two hours), and when `kelly_criterion` or `payoff_ratio` has no winning or no losing trade. A run with no trades and a flat equity curve has every ratio `None`. `win_rate`, `avg_trade_return`, `avg_trade_duration_secs` and `expectancy` are `None` without trades; `avg_win_return`, `avg_win_duration_secs` and `largest_win` without a winning trade; `avg_loss_return`, `avg_loss_duration_secs` and `largest_loss` without a losing trade. When ranking by one of them, a `None` ranks above every finite value when the ratio is unbounded in its favour (a positive excess return with no deviation, a positive return with no drawdown or one whose annualised rate overflows, wins with no loss, gains with no losing bar) and below every finite value otherwise. In `MonteCarloResult::sharpe_ratio` and `profit_factor` a percentile or mean is `None` when it is unbounded. A simulation whose Sharpe or profit factor is undefined (zero mean with no deviation, or no gain and no loss) is left out of that distribution and counted in `undefined_sharpe_paths` or `undefined_profit_factor_paths`; when every simulation is left out, every value is `None`. `BenchmarkMetrics::information_ratio` is `None` when fewer than 2 bars align with the benchmark or tracking error is zero. `BenchmarkMetrics::tracking_error` is `None` when fewer than 2 bars align with the benchmark. `beta` is `None` in that case too, and when the benchmark's aligned returns have no variance. `jensens_alpha` is `None` whenever `beta` is.

### Conventions

- `calmar_ratio` divides the run's annualised return by its maximum drawdown over the whole run, the MAR form, not over a trailing 36 months.
- The equity curve starts at the first candle, so warmup bars count toward `annualized_return`, volatility, Sharpe and Sortino as flat bars.
- Idle cash and short-sale proceeds earn no interest, while `risk_free_rate` is still subtracted from every bar's return in Sharpe, Sortino, Martin and Jensen's alpha. A strategy that is often out of the market scores lower as the rate rises.
- On the bar a limit or stop entry fills, the stop-loss and take-profit are tested over the part of the bar that can follow the fill, as in the table below. Where the bar cannot say whether the stop-loss traded before or after the fill, it is assumed to come after, matching the stop-before-target rule on any other bar. On that bar the trailing stop trails from the entry price, not the bar's high or low; from the next bar on, it counts the fill bar's close, and its high (low for shorts) only where it traded after the fill. Portfolio runs fill every entry at the open. A take-profit fills as a limit order: slippage and the spread never push it past its level.
- Position sizes are fractional shares.
- A single-symbol run stops when equity reaches zero at a finite, positive close (a bar with a zero or invalid close does not end it): the open position closes at that bar's close, equity is floored at zero, the equity curve continues at zero through the last bar so bar counts and annualisation cover the whole input, and `diagnostics` records when.
- With `close_at_end` (the default), every walk-forward out-of-sample window closes its open position on its last bar, so a trade that would span two windows is two trades, each paying exit costs.
- Benchmark alpha, tracking error and information ratio annualise by `benchmark_bars_per_year`, else `bars_per_year`, over the aligned bars, so pair a benchmark of the same interval. `Ticker::backtest_with_benchmark` without a config sets `benchmark_bars_per_year` to the sparser of the symbol's and the benchmark's calendars, since the pairs exist only on bars both trade: 252 for daily crypto against an equity index. A return across a bar that only one series has, such as an exchange holiday, has no partner and is left out of beta, alpha, tracking error and information ratio.
- Dividends passed to `run_with_dividends` or `run_with_benchmark` are cash amounts in the candles' split basis, timestamped at the ex-date, and the candles' `close` must not be dividend-adjusted. An adjusted close already includes the dividends, so crediting them again counts them twice.

Levels tested on the bar a pending entry fills (shorts mirror):

| Entry fill | Stop-loss | Take-profit |
|---|---|---|
| At the bar's open | Tested over the whole bar, before the take-profit | Tested over the whole bar |
| Limit, inside the bar | Tested: the bar can reach it only after the fill | Tested against the close only: the high may predate the fill, the close does not |
| Stop entry, inside the bar | Tested: if reached, assumed to come after the fill | Tested only if the bar does not reach the stop-loss |

## Advanced result analysis

### Rolling analytics

```rust no_run feature=backtesting
use finance_query::backtesting::SmaCrossover;
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let result = ticker.backtest(SmaCrossover::new(10, 20), Interval::OneDay, TimeRange::OneYear, None).await?;

    let sharpe_30 = result.rolling_sharpe(30);      // rolling 30-bar Sharpe ratio
    let drawdowns  = result.drawdown_series();       // drawdown at each equity point
    let win_rate_20 = result.rolling_win_rate(20);  // rolling 20-trade win rate
    Ok(())
}
```

### Temporal breakdown

```rust no_run feature=backtesting
use finance_query::backtesting::SmaCrossover;
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let result = ticker.backtest(SmaCrossover::new(10, 20), Interval::OneDay, TimeRange::TwoYears, None).await?;

    // Break performance down by calendar period
    let by_year  = result.by_year();         // BTreeMap<i32, PerformanceMetrics>, chronological
    let by_month = result.by_month();        // BTreeMap<(i32, u32), PerformanceMetrics>, chronological
    let by_dow   = result.by_day_of_week();  // HashMap<Weekday, PerformanceMetrics>

    for (year, metrics) in &by_year {
        println!("{year}: {:.2}%", metrics.total_return * 100.0);
    }
    Ok(())
}
```

`by_year` and `by_month` attribute each trade to the period it closed in, in UTC. A period's equity slice opens at the previous period's last bar, so the return into its first bar counts toward it, and its drawdown is measured from its own running peak. `by_day_of_week` attributes each trade to the UTC weekday it closed on, and its equity side compounds only the returns of bars falling on that weekday.

### Tag-based filtering

Tag signals and trades to analyze subsets of your strategy:

```rust no_run feature=backtesting
use finance_query::backtesting::SmaCrossover;
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let result = ticker.backtest(SmaCrossover::new(10, 20), Interval::OneDay, TimeRange::OneYear, None).await?;

    let tagged_trades  = result.trades_by_tag("breakout");
    let tagged_metrics = result.metrics_by_tag("breakout");
    let all_tags       = result.all_tags();
    Ok(())
}
```

### Diagnostics

Engine warnings and notes (e.g., skipped bars, insufficient capital):

```rust no_run feature=backtesting
use finance_query::backtesting::SmaCrossover;
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let result = ticker.backtest(SmaCrossover::new(10, 20), Interval::OneDay, TimeRange::OneYear, None).await?;

    for msg in &result.diagnostics {
        println!("⚠ {msg}");
    }
    Ok(())
}
```

## Order types

By default all signals fill at market. Use limit, stop, and stop-limit orders for more realistic fills (signal construction is pure, so this example runs as a real test):

```rust feature=backtesting
use finance_query::backtesting::Signal;

let ts = 0i64;    // use actual candle timestamp in practice
let px = 150.0;   // use actual candle close in practice

// Market (default)
let market_entry = Signal::long(ts, px);

// Buy limit: fill only if price reaches limit_price (below current)
let limit_entry  = Signal::buy_limit(ts, px, 148.0);

// Buy stop: fill when price breaks above stop_price
let stop_entry   = Signal::buy_stop(ts, px, 152.0);

// Buy stop-limit: trigger at stop, fill at limit or better
let stop_limit   = Signal::buy_stop_limit(ts, px, 152.0, 153.0);

// Sell limit / stop: short entries (exits always fill at market)
let limit_short  = Signal::sell_limit(ts, px, 160.0);
let stop_short   = Signal::sell_stop(ts, px, 145.0);
```

### Order expiry

Pending orders that haven't filled cancel after N bars:

```rust feature=backtesting
use finance_query::backtesting::Signal;

let (ts, px) = (0i64, 150.0);
let signal = Signal::buy_limit(ts, px, 148.0)
    .expires_in_bars(5);  // cancel if not filled within 5 bars
```

### Per-trade bracket orders

Override global stop-loss / take-profit / trailing-stop on a per-signal basis. Stop-loss and trailing-stop rates must be greater than 0 and at most 1, and a take-profit rate must be finite and greater than 0, the same ranges `BacktestConfig` accepts; anything else is an error:

```rust feature=backtesting
use finance_query::backtesting::Signal;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (ts, px) = (0i64, 150.0);
    let signal = Signal::long(ts, px)
        .stop_loss(0.03)?       // 3% stop for this trade
        .take_profit(0.10)?     // 10% take-profit for this trade
        .trailing_stop(0.02)?;  // 2% trailing stop for this trade
    Ok(())
}
```

### Scale in / out

Add to or partially exit an existing position:

```rust feature=backtesting
use finance_query::backtesting::Signal;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (ts, px) = (0i64, 150.0);
    let add_to_position = Signal::scale_in(ts, px, 0.25)?;   // add 25% of equity to the position
    let reduce_position = Signal::scale_out(ts, px, 0.50)?;  // exit 50% of position
    Ok(())
}
```

Each scale-out records its own `Trade` with `is_partial` set, so one position can add several trades to `total_trades`, `win_rate`, `profit_factor` and the other per-trade statistics.

### Signal tags

Label signals for post-backtest filtering with `trades_by_tag` / `metrics_by_tag`:

```rust feature=backtesting
use finance_query::backtesting::Signal;

let (ts, px) = (0i64, 150.0);
let signal = Signal::long(ts, px)
    .tag("breakout")
    .tag("high-volume");
```

## Ensemble strategy

Combine multiple strategies and aggregate their signals with a voting rule:

```rust no_run feature=backtesting
use finance_query::backtesting::{EnsembleStrategy, EnsembleMode, SmaCrossover, RsiReversal};
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;

    let ensemble = EnsembleStrategy::new("Ensemble")
        .add(SmaCrossover::new(10, 50), 0.6)?
        .add(RsiReversal::new(14), 0.4)?
        .mode(EnsembleMode::WeightedMajority);

    let result = ticker.backtest(ensemble, Interval::OneDay, TimeRange::OneYear, None).await?;
    Ok(())
}
```

Voting modes:

| Mode | Description |
|------|-------------|
| `WeightedMajority` | Each vote counts weight times signal strength, and the direction with the highest total wins (default) |
| `Unanimous` | A signal only if every member that votes agrees; members that hold abstain |
| `AnySignal` | The first member to signal wins, in the order added |
| `StrongestSignal` | The signal with the highest strength wins |

## Higher-timeframe conditions

Evaluate a condition on a coarser timeframe within a lower-timeframe strategy using `htf()`:

```rust feature=backtesting
use finance_query::backtesting::StrategyBuilder;
use finance_query::backtesting::refs::*;
use finance_query::backtesting::condition::*;
use finance_query::backtesting::refs::htf;
use finance_query::Interval;

// Use daily RSI as a filter inside a 15-minute strategy
let strategy = StrategyBuilder::new("HTF RSI Filter")
    .entry(
        rsi(14).crosses_below(30.0)
            .and(htf(Interval::OneDay, rsi(14).above(40.0)))
    )
    .exit(rsi(14).crosses_above(70.0))
    .build();
```

HTF scope applies to computed indicators (RSI, SMA, MACD, etc.) and to [custom indicators](#custom-indicators). Price-action refs (`price()`, `volume()`, etc.) stay on the base timeframe, except under a windowed combinator such as `close().highest(4)`.

## Custom indicators

A series the built-in indicators do not cover can be computed once per run instead of on every bar. `custom()` wraps a closure over the full candle history and returns one value per candle (`None` where the value is not defined yet):

```rust feature=backtesting
use finance_query::backtesting::StrategyBuilder;
use finance_query::backtesting::condition::*;
use finance_query::backtesting::refs::*;

let spread = custom("spread", |candles| {
    candles.iter().map(|c| Some(c.high - c.low)).collect()
});

let strategy = StrategyBuilder::new("Wide Bars")
    .entry(price().above(sma(20)).and(spread.clone().above(2.0)))
    .exit(price().below(sma(20)))
    .build();
```

The name identifies the series: two refs with the same name are the same series, so the closure still runs once when entry and exit both build it. Reusing a name for a different closure is not detected and the first one built wins. Values that are NaN or infinite become `None`, and a series whose length differs from the candle count is an error with `BacktestError::InvalidParameter`.

### Parameterized indicators

Implement `CustomIndicator` when the series has parameters. `key()` identifies the series, so it must include them. The engine stores every custom series under `custom:{key}`, so a key cannot shadow a built-in indicator. `warmup_bars()` raises the warmup period of strategies built with `StrategyBuilder`; a hand-written `Strategy` keeps its own `warmup_period`, and a series used under `htf()` reports no warmup:

```rust feature=backtesting
use finance_query::backtesting::refs::*;
use finance_query::backtesting::StrategyBuilder;
use finance_query::indicators::{self, CustomIndicator, IndicatorInput, IndicatorOutput};

struct Smoothed {
    period: usize,
}

impl CustomIndicator for Smoothed {
    fn key(&self) -> String {
        format!("smoothed_{}", self.period)
    }

    fn compute(&self, input: &IndicatorInput<'_>) -> indicators::Result<IndicatorOutput> {
        let alpha = 2.0 / (self.period as f64 + 1.0);
        let mut prev: Option<f64> = None;
        let series: Vec<Option<f64>> = input
            .candles()
            .iter()
            .map(|c| {
                let next = prev.map_or(c.close, |p| p + alpha * (c.close - p));
                prev = Some(next);
                Some(next)
            })
            .collect();
        Ok(series.into())
    }

    fn warmup_bars(&self) -> usize {
        self.period
    }
}

let strategy = StrategyBuilder::new("Smoothed Trend")
    .entry(price().crosses_above(indicator(Smoothed { period: 10 })))
    .exit(price().crosses_below(indicator(Smoothed { period: 10 })))
    .build();
```

`indicator()` builds a fresh value per call, so a `GridSearch` factory can construct `indicator(Smoothed { period })` from each candidate's parameters.

An indicator with several lines returns `IndicatorOutput::multi([("upper", upper), ("lower", lower)])` instead of a single series. Pick a line with `CustomRef::output`, as in `indicator(Channel { period: 20 }).output("upper")`; a ref over a multi-output indicator without `output` is an error. `Chart::custom` runs the same indicator outside a backtest, see [Indicators](indicators.md).

An indicator that reads a built-in series lists it in `required_indicators()`. The engine computes those before the custom series, so returning `vec![Indicator::sma(20)]` makes `input.series("sma_20")` available in `compute`, under `htf()` as well. Outside a backtest `input.series` is always `None`. Built-in series keys are `{function}_{params}`, or `{function}_{output}_{params}` for multi-output indicators, such as `sma_20`, `macd_signal_12_26_9` and `bollinger_bands_upper_20_2`.

A strategy written against the `Strategy` trait directly declares its series in `custom_indicators()` with `CustomSeries::new(Smoothed { period })` and reads them with `ctx.indicator("custom:smoothed_10")`.

### Combining references

Any reference can be combined with another reference or an `f64` using `add`, `sub`, `mul`, `div` and `abs`. These are evaluated per bar from the operands' values. A result that is not finite, including division by zero, is `None`. `lag(n)`, `highest(n)` and `lowest(n)` look back over the series and are computed once per run; `highest` and `lowest` are `None` until `n` values are available.

```rust feature=backtesting
use finance_query::backtesting::StrategyBuilder;
use finance_query::backtesting::refs::*;

let strategy = StrategyBuilder::new("Spread Breakout")
    .entry(
        sma(10)
            .sub(sma(50))
            .div(close())
            .above(constant(0.02)),
    )
    .exit(close().below(close().lag(1).lowest(20)))
    .build();
```

These combinators also work inside `htf()`, where `htf(Interval::OneWeek, close().highest(4))` is the highest weekly close of the last four weeks. A windowed combinator over a price ref is the one case where a price ref is read on the higher timeframe instead of the base timeframe.

## Strategies from JSON

A `StrategySpec` describes a strategy as JSON that mirrors `StrategyBuilder`, so config files and other callers can run their own strategies through one validation path. Closures are not part of the format; combinators are the way to extend it. Parsing checks every name, parameter and limit and reports the failing path, such as `entry.and[1].above[1].sma: period must be 1..=500`.

```rust feature=backtesting covers=finance_query::backtesting::StrategySpec::from_json
use finance_query::backtesting::{BacktestConfig, BacktestEngine, StrategySpec};
use finance_query::{Candle, init};

let spec = StrategySpec::from_json(
    r#"{
        "name": "Price vs SMA",
        "entry": {"crossesAbove": ["close", {"sma": 20}]},
        "exit": {"or": [{"crossesBelow": ["close", {"sma": 20}]}, {"stopLoss": 0.05}]}
    }"#,
)
.unwrap();

let candles: Vec<Candle> = (0..600)
    .map(|i| {
        let close = 100.0 + (i as f64 / 4.0).sin() * 8.0;
        init!(Candle {
            timestamp: 1_700_000_000_i64 + i as i64 * 86_400,
            open: close,
            high: close + 1.0,
            low: close - 1.0,
            close,
            volume: 1_000_000.0,
            adj_close: Some(close),
            ..Default::default()
        })
    })
    .collect();

let engine = BacktestEngine::new(BacktestConfig::default());
let result = engine.run("SYNTH", &candles, spec.build().unwrap()).unwrap();
assert!(result.metrics.total_trades > 0);
```

Every node is a number, a string, or an object with one key that names the node. Field names are camelCase and unknown fields are rejected. The top level takes `version` (optional, `1` is the only value), `name` (default `"Custom Strategy"`), `entry` and `exit` (required), `short` (`{"entry": ..., "exit": ...}`), `regimeFilter` and `warmup`.

### References

A number is a constant. A bare string is a reference without parameters. An object names a reference and gives its parameters; a reference with a single period also accepts the period itself, so `{"sma": 20}` and `{"sma": {"period": 20}}` are the same.

| Form | Names |
|---|---|
| Number | A constant, e.g. `30` |
| Bare string | `close` (alias `price`), `open`, `high`, `low`, `volume`, `typicalPrice`, `medianPrice`, `priceChangeRate`, `gapRate`, `candleRange`, `candleBody`, `isBullish`, `isBearish`, `trueRange`, `obv`, `vwap`, `accumulationDistribution`, `chaikinOscillator` |
| `{"name": period}` | `sma`, `ema`, `wma`, `dema`, `tema`, `hma`, `vwma`, `mcginleyDynamic`, `rsi`, `cci`, `williamsR`, `cmo`, `momentum`, `roc`, `mfi`, `adx`, `choppinessIndex`, `atr`, `cmf`, `relativeVolume` |
| Parameters | `alma {period, offset, sigma}`, `awesomeOscillator {fast, slow}`, `coppockCurve {longRoc, shortRoc, wmaPeriod}`, `parabolicSar {step, max}`, `balanceOfPower {period?}` (a bare `"balanceOfPower"` also works) |
| Parameters and `output` | `macd {fast, slow, signal}`: `line`, `signal`, `histogram`. `bollingerBands {period, stdDev}`, `keltnerChannels {period, atrPeriod, multiplier}`, `donchianChannels {period}`: `upper`, `middle`, `lower`. `stochastic {kPeriod, kSlow, dPeriod}`, `stochasticRsi {rsiPeriod, stochPeriod, kPeriod, dPeriod}`: `k`, `d`. `supertrend {period, multiplier}`: `value`, `isUptrend` (1.0 or 0.0). `aroon {period}`: `up`, `down`. `elderRay {period}`: `bullPower`, `bearPower`. `ichimoku {conversion, base, spanB, lagging, displacement}` (defaults 9, 26, 52, 26, 26): `conversionLine`, `baseLine`, `leadingSpanA`, `leadingSpanB`, `laggingSpan` |
| Combinators | `{"add" \| "sub" \| "mul" \| "div": [ref, ref]}`, `{"abs": ref}`, `{"lag" \| "highest" \| "lowest": {"of": ref, "bars": n}}` |

`macd` and `awesomeOscillator` require `fast` below `slow`, and `hma` needs a period of at least 2.

For example, `{"macd": {"fast": 12, "slow": 26, "signal": 9, "output": "histogram"}}` is the MACD histogram.

### Conditions

| Form | Meaning |
|---|---|
| `{"above" \| "below" \| "crossesAbove" \| "crossesBelow": [ref, ref]}` | Comparison. A number on the right is a threshold. |
| `{"between": {"ref": ref, "low": x, "high": y}}` | `low <= value <= high` |
| `{"equals": {"ref": ref, "value": x, "tolerance": t}}` | Value within `t` of `x`; `tolerance` is required and not negative |
| `{"and": [cond, ...]}`, `{"or": [cond, ...]}` | At least two operands, evaluated in order |
| `{"not": cond}` | Negation |
| `{"stopLoss" \| "takeProfit" \| "trailingStop" \| "trailingTakeProfit": rate}` | Position exits; `rate` is a fraction (`0.05` is 5%), greater than 0 and at most 1 for `stopLoss` and `trailingStop`, finite and greater than 0 for `takeProfit` and `trailingTakeProfit` |
| `{"heldForBars": n}` | Position held for at least `n` bars |
| `"hasPosition"`, `"noPosition"`, `"isLong"`, `"isShort"`, `"inProfit"`, `"inLoss"` | Position state |
| `{"htf": {"interval": "1wk", "condition": cond, "region": "JP"}}` | Evaluate `cond` on a higher timeframe; `region` is optional and `htf` does not nest |

### Limits

`StrategySpec::from_json` and `from_value` apply `SpecLimits::default()`: nesting depth 12, 96 nodes, 16 computed series (distinct indicators, derived series and higher-timeframe series), periods, lags and windows from 1 to 500, 4 `htf` conditions and 8192 bytes of canonical JSON. `from_value_with` takes explicit limits. `Deserialize` always uses the defaults, so text written by a spec built with relaxed limits must be read back through `from_value_with` with the same limits.

`to_value()` and `Serialize` produce the canonical form, in which `price` becomes `close`, whole numbers are integers, and defaulted parameters are written out. Two spellings of one strategy serialize identically.

### Over REST, GraphQL and MCP

The REST endpoint, GraphQL and the MCP `run_backtest` tool take a spec in place of a prebuilt strategy. Give exactly one of `strategy` or `spec`; both or neither is a 400 (MCP: invalid params). An invalid spec is a 400 whose message carries the failing path and reason. The server always applies `SpecLimits::default()`, and a request body over 2 MiB is refused before parsing, on `POST /v2/backtest/{symbol}` and `POST /graphql` alike.

A prebuilt strategy is `strategy: {"id": ..., "params": {...}}`, where `params` holds the strategy's own knobs (`fastPeriod`, `period`, `exitAtMiddle` and the like). Execution settings (`initialCapital`, `commissionRate`, `stopLossRate` and so on) live in a separate `config` object that applies to both kinds. The MCP tool keeps flat arguments (`strategy`, `fast_period`, `initial_capital` and so on), and strategy knobs sent alongside a `spec` are rejected there with an error that names them. A spec with a `short` leg turns `allowShort` on unless the request sets it.

The response has the same fields as for a prebuilt strategy, with `strategyName` set to the spec's `name`. The MCP tool also returns `openPosition`, which the REST and GraphQL results do not carry.

```bash
curl -X POST localhost:8000/v2/backtest/AAPL -H 'content-type: application/json' -d '{
  "interval": "1d",
  "range": "1y",
  "spec": {
    "name": "Price vs SMA",
    "entry": {"crossesAbove": ["close", {"sma": 20}]},
    "exit": {"or": [{"crossesBelow": ["close", {"sma": 20}]}, {"stopLoss": 0.05}]}
  },
  "config": {"initialCapital": 25000}
}'
```

A prebuilt strategy over REST:

```bash
curl -X POST localhost:8000/v2/backtest/AAPL -H 'content-type: application/json' -d '{
  "strategy": {"id": "sma_crossover", "params": {"fastPeriod": 5, "slowPeriod": 30}},
  "config": {"commissionRate": 0.001}
}'
```

GraphQL takes the same spec document as the `spec: JSON` argument of `backtest`, with `strategy` left out:

```graphql
query($spec: JSON) {
  backtest(symbol: "AAPL", spec: $spec, interval: ONE_DAY, range: ONE_YEAR) {
    strategyName
    metrics { totalReturn totalTrades }
  }
}
```

## Benchmark comparison

Compare your strategy against a benchmark symbol. The benchmark chart comes from the same providers as the ticker, so pick a symbol the routed `CHART` provider serves; a failed benchmark fetch returns `BacktestError::Chart` with the benchmark symbol in its message. Only the time span both series cover is compared, matched by bar period rather than exact timestamp. The period is the coarser of the two series', classified from each one's median bar spacing: daily, weekly, monthly and yearly bars are UTC calendar dates, ISO weeks, months and years, and intraday bars are fixed-width buckets from the Unix epoch. Daily bars stamped at different times of the same UTC day are the same bar, and a finer series compounds into the coarser one's bars. Daily bars stamped either side of 00:00 UTC fall on different dates and do not match. Buy-and-hold returns run from the first to the last shared bar, and beta, alpha, tracking error and information ratio pair returns over the same two bars. Buy-and-hold and benchmark returns are total returns, like the strategy's: each symbol's dividends are reinvested at the close of their ex-date bar. When the benchmark's dividends cannot be fetched, the benchmark uses price returns and `diagnostics` says so. A benchmark that shares no span with the symbol is an `InvalidParameter` error:

```rust no_run feature=backtesting
use finance_query::backtesting::SmaCrossover;
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let result = ticker.backtest_with_benchmark(
        SmaCrossover::new(10, 50),
        Interval::OneDay,
        TimeRange::OneYear,
        None,
        "SPY",  // benchmark symbol
    ).await?;

    if let Some(bench) = &result.benchmark {
        println!("Strategy return:   {:.2}%", result.metrics.total_return * 100.0);
        println!("Benchmark return:  {:.2}%", bench.benchmark_return * 100.0);
        println!("Buy & hold return: {:.2}%", bench.buy_and_hold_return * 100.0);
        println!("Alpha: {:.4?}", bench.jensens_alpha);
        println!("Beta:  {:.4?}", bench.beta);
        println!("Information Ratio: {:.4?}", bench.information_ratio);
    }
    Ok(())
}
```

## Strategy comparison

Rank multiple strategy results by a chosen metric. Results can come from `ticker.backtest` or, as here, from the offline engine. This example runs as a real test:

```rust feature=backtesting
use finance_query::backtesting::{
    BacktestComparison, BacktestConfig, BacktestEngine, MacdSignal, OptimizeMetric,
    RsiReversal, SmaCrossover,
};
use finance_query::{Candle, init};

// Deterministic synthetic candles. `Candle` is #[non_exhaustive] outside
// the crate, so build it with `init!`. With live data: `chart.candles`.
fn synthetic_candles(n: usize) -> Vec<Candle> {
    (0..n)
        .map(|i| {
            let close = 100.0 + (i as f64 / 4.0).sin() * 8.0;
            init!(Candle {
                timestamp: 1_700_000_000_i64 + i as i64 * 86_400,
                open: close,
                high: close + 1.0,
                low: close - 1.0,
                close,
                volume: 1_000_000.0,
                adj_close: Some(close),
                ..Default::default()
            })
        })
        .collect()
}

let candles = synthetic_candles(1000);
let config = BacktestConfig::zero_cost();

let result_sma = BacktestEngine::new(config.clone())
    .run("SYNTH", &candles, SmaCrossover::new(10, 20)).unwrap();
let result_rsi = BacktestEngine::new(config.clone())
    .run("SYNTH", &candles, RsiReversal::new(14)).unwrap();
let result_macd = BacktestEngine::new(config)
    .run("SYNTH", &candles, MacdSignal::new(12, 26, 9)).unwrap();

let report = BacktestComparison::new()
    .add("SMA Crossover", result_sma)
    .add("RSI Reversal", result_rsi)
    .add("MACD Signal", result_macd)
    .ranked_by(OptimizeMetric::SharpeRatio);

println!("Winner: {:?}", report.winner());

assert_eq!(report.table().len(), 3);
for row in report.table() {
    println!(
        "#{} {} — Sharpe {:.2?}, Return {:.2}%",
        row.rank, row.label, row.sharpe_ratio, row.total_return * 100.0,
    );
}
```

## Parameter optimization

### Grid search

Exhaustive parallel search over all parameter combinations. The grid has no size cap: it runs one backtest per combination, the product of every range's length, so count it before a run. Every optimizer and walk-forward run simulates without dividends, so candidates are scored on price alone. Optimization works on any candle slice, so this example runs as a real test on synthetic data:

```rust feature=backtesting
use finance_query::backtesting::{
    BacktestConfig, GridSearch, OptimizeMetric, ParamRange, SmaCrossover,
};

// Deterministic synthetic candles; with live data: `chart.candles`.
fn synthetic_candles(n: usize) -> Vec<finance_query::Candle> {
    (0..n)
        .map(|i| {
            let close = 100.0 + (i as f64 / 4.0).sin() * 8.0;
            serde_json::from_value(serde_json::json!({
                "timestamp": 1_700_000_000_i64 + i as i64 * 86_400,
                "open": close, "high": close + 1.0, "low": close - 1.0,
                "close": close, "volume": 1_000_000_i64, "adjClose": close,
            }))
            .unwrap()
        })
        .collect()
}

let candles = synthetic_candles(1000);
let config = BacktestConfig::zero_cost();

let report = GridSearch::new()
    .param("fast", ParamRange::int_range(5, 15, 5))
    .param("slow", ParamRange::int_range(20, 60, 10))
    .optimize_for(OptimizeMetric::SharpeRatio)
    .run("SYNTH", &candles, &config, |params| {
        SmaCrossover::new(
            params["fast"].as_int() as usize,
            params["slow"].as_int() as usize,
        )
    }).unwrap();

assert!(report.n_evaluations > 0);
println!("Best Sharpe: {:.2?}", report.best.result.metrics.sharpe_ratio);
println!("Best params: fast={}, slow={}",
    report.best.params["fast"].as_int(),
    report.best.params["slow"].as_int(),
);
println!("Evaluated {} combinations", report.n_evaluations);
```

### Bayesian search (SAMBO)

Adaptive search using a surrogate model, which is much faster for larger parameter spaces. It is also fully offline and runs as a real test:

```rust feature=backtesting
use finance_query::backtesting::{
    BacktestConfig, BayesianSearch, OptimizeMetric, ParamRange, SmaCrossover,
};

// Deterministic synthetic candles; with live data: `chart.candles`.
fn synthetic_candles(n: usize) -> Vec<finance_query::Candle> {
    (0..n)
        .map(|i| {
            let close = 100.0 + (i as f64 / 4.0).sin() * 8.0;
            serde_json::from_value(serde_json::json!({
                "timestamp": 1_700_000_000_i64 + i as i64 * 86_400,
                "open": close, "high": close + 1.0, "low": close - 1.0,
                "close": close, "volume": 1_000_000_i64, "adjClose": close,
            }))
            .unwrap()
        })
        .collect()
}

let candles = synthetic_candles(1000);
let config = BacktestConfig::zero_cost();

let report = BayesianSearch::new()
    .param("fast", ParamRange::int_bounds(5, 19))
    .param("slow", ParamRange::int_bounds(20, 200))
    .max_evaluations(100)
    .initial_points(10)
    .ucb_beta(2.0)
    .seed(42)
    .optimize_for(OptimizeMetric::SharpeRatio)
    .run("SYNTH", &candles, &config, |params| {
        SmaCrossover::new(
            params["fast"].as_int() as usize,
            params["slow"].as_int() as usize,
        )
    }).unwrap();

// Convergence curve shows best score at each evaluation
assert!(!report.convergence_curve.is_empty());
println!("Convergence: {:?}", report.convergence_curve);
```

`ParamRange` constructors:

| Constructor | Description |
|-------------|-------------|
| `int_range(s, e, step)` | Integer grid (GridSearch) |
| `float_range(s, e, step)` | Float grid (GridSearch) |
| `int_bounds(s, e)` | Integer bounds, step=1 (BayesianSearch) |
| `float_bounds(s, e)` | Continuous float (BayesianSearch) |

`OptimizeMetric` variants: `TotalReturn`, `SharpeRatio`, `SortinoRatio`, `CalmarRatio`, `ProfitFactor`, `WinRate`, `MinDrawdown`, `OmegaRatio`, `Expectancy`

### Multi-objective (Pareto) search

Optimizing one metric hides its cost in the others: the best Sharpe in a sweep may
also carry the worst drawdown. `run_pareto` takes two or more objectives and
returns every parameter set that no other set beats outright, and leaves the
trade-off to you.

Both optimizers expose it. Grid evaluates the full grid; Bayesian steers its
search by the first objective and scores the finished runs against the rest.

```rust feature=backtesting
use finance_query::backtesting::{
    BacktestConfig, GridSearch, OptimizeMetric, ParamRange, SmaCrossover,
};

let report = GridSearch::new()
    .param("fast", ParamRange::int_range(5, 15, 5))
    .param("slow", ParamRange::int_range(20, 60, 10))
    .run_pareto(
        "AAPL",
        &[],
        &BacktestConfig::default(),
        &[OptimizeMetric::SharpeRatio, OptimizeMetric::MinDrawdown],
        |params| {
            SmaCrossover::new(
                params["fast"].as_int() as usize,
                params["slow"].as_int() as usize,
            )
        },
    );
```

`ParetoReport` carries the `front` (sorted best-first on the first objective, each
point holding its `params`, `result`, and per-objective `scores`, each an `ObjectiveScore` that is a finite `Value`, `Unbounded` or `Undefined`) alongside three
counts that partition every evaluation: `front.len()`, `dominated_count`, and
`non_finite_count`.

## Walk-forward validation

Validate out-of-sample performance by rolling an in-sample optimization window across the data. Each out-of-sample run gets the `warmup - 1` bars before its window as indicator lookback and trades from the window's first bar, which has the same `StrategyContext::index` an in-sample run gives its first tradable bar. This example runs as a real test, with synthetic candles standing in for a fetched chart:

```rust feature=backtesting
use finance_query::backtesting::{
    BacktestConfig, GridSearch, OptimizeMetric, ParamRange, SmaCrossover, WalkForwardConfig,
};

// Deterministic synthetic candles; with live data: `chart.candles`.
fn synthetic_candles(n: usize) -> Vec<finance_query::Candle> {
    (0..n)
        .map(|i| {
            let close = 100.0 + (i as f64 / 4.0).sin() * 8.0;
            serde_json::from_value(serde_json::json!({
                "timestamp": 1_700_000_000_i64 + i as i64 * 86_400,
                "open": close, "high": close + 1.0, "low": close - 1.0,
                "close": close, "volume": 1_000_000_i64, "adjClose": close,
            }))
            .unwrap()
        })
        .collect()
}

let candles = synthetic_candles(1000);

let grid = GridSearch::new()
    .param("fast", ParamRange::int_range(5, 15, 5))
    .param("slow", ParamRange::int_range(20, 60, 10))
    .optimize_for(OptimizeMetric::SharpeRatio);

let config = BacktestConfig::builder()
    .initial_capital(10_000.0)
    .commission_rate(0.001)
    .build()
    .unwrap();

let report = WalkForwardConfig::new(grid, config)
    .in_sample_bars(252)      // 1 year in-sample
    .out_of_sample_bars(63)   // 1 quarter out-of-sample
    .run("SYNTH", &candles, |params| {
        SmaCrossover::new(
            params["fast"].as_int() as usize,
            params["slow"].as_int() as usize,
        )
    }).unwrap();

assert!(!report.windows.is_empty());
println!("OOS Return:      {:.2}%", report.aggregate_metrics.total_return * 100.0);
println!("Consistency:     {:.1}%", report.consistency_ratio * 100.0);
println!("Windows tested:  {}", report.windows.len());

for w in &report.windows {
    println!(
        "Window {}: IS {:.1}% → OOS {:.1}%",
        w.window,
        w.in_sample.metrics.total_return * 100.0,
        w.out_of_sample.metrics.total_return * 100.0,
    );
}
```

## Monte Carlo simulation

Stress-test a backtest result by running thousands of randomised trade-sequence simulations (runs as a real test, since the input result comes from the offline engine). Each trade enters a simulation as its P&L over the equity realised just before it exited, so leverage, scale-outs, overlapping positions and every sizing mode move a simulated path as far as they moved the backtest, and a shuffle of the observed trades ends on the observed realised return. Simulated equity is compounded from trade to trade, so max drawdown leaves out the swings while a position is open, and profit factor sums each simulated trade's P&L in currency. `IidShuffle` reorders the same trades, so every simulation has the observed total return and Sharpe and only max drawdown and profit factor vary; use `Bootstrap` or a block bootstrap for a distribution of returns. `p5` is the adverse tail of return, Sharpe and profit factor, and `p95` the adverse tail of drawdown:

```rust feature=backtesting
use finance_query::backtesting::{
    BacktestConfig, BacktestEngine, MonteCarloConfig, MonteCarloMethod, SmaCrossover,
};

// Deterministic synthetic candles; with live data: `chart.candles`.
fn synthetic_candles(n: usize) -> Vec<finance_query::Candle> {
    (0..n)
        .map(|i| {
            let close = 100.0 + (i as f64 / 4.0).sin() * 8.0;
            serde_json::from_value(serde_json::json!({
                "timestamp": 1_700_000_000_i64 + i as i64 * 86_400,
                "open": close, "high": close + 1.0, "low": close - 1.0,
                "close": close, "volume": 1_000_000_i64, "adjClose": close,
            }))
            .unwrap()
        })
        .collect()
}

let result = BacktestEngine::new(BacktestConfig::zero_cost())
    .run("SYNTH", &synthetic_candles(1000), SmaCrossover::new(10, 20))
    .unwrap();

let mc = MonteCarloConfig::new()
    .seed(42)
    .num_simulations(1_000)
    .method(MonteCarloMethod::Bootstrap)
    .run(&result);

assert!(mc.total_return_dist.p5 <= mc.total_return_dist.p95);
println!("Return p5:  {:.2}%", mc.total_return_dist.p5 * 100.0);
println!("Return p50: {:.2}%", mc.total_return_dist.p50 * 100.0);
println!("Return p95: {:.2}%", mc.total_return_dist.p95 * 100.0);
println!("Drawdown p95: {:.2}%", mc.max_drawdown.p95 * 100.0);
println!("Sharpe p50:   {:.2?}", mc.sharpe_ratio.p50);
```

`MonteCarloMethod` variants:

| Method | Description |
|--------|-------------|
| `IidShuffle` (default) | Reorder the observed trade returns: only drawdown and profit factor vary |
| `Bootstrap` | Draw trade returns with replacement (i.i.d. assumption) |
| `block_bootstrap(block_size)` | Resample contiguous blocks to preserve autocorrelation |
| `stationary_bootstrap(mean_block_size)` | Random-length blocks (geometric distribution) |
| `Parametric` | Fit normal distribution to trade returns and sample |

## Portfolio backtesting

Run the same strategy across multiple symbols with a shared capital pool. `PortfolioEngine` works on plain candle data, so this example runs as a real test.

Margin, financing, and the `position_sizing` schemes all carry over from the single-symbol engine, applied at the account level. Buying power is portfolio equity times `max_leverage` minus the gross exposure of every open position, so a short's sale proceeds never fund another symbol's entry. Short borrow accrues per short position on its own bars; margin interest on a debit cash balance accrues once per portfolio bar, split across open positions by gross exposure so it exits through their trades. The maintenance check compares portfolio equity against `maintenance_margin_rate` of total gross exposure (after the bar's stops, at the close) and liquidates positions largest exposure first, ties alphabetical, until the requirement holds; an unlevered long-only book is never checked. Sizing schemes read each symbol's own ATR/volatility series and closed-trade history, and scale the allocation mode's share by the fraction of the risk budget they ask for.

```rust feature=backtesting
use finance_query::backtesting::portfolio::{
    PortfolioConfig, PortfolioEngine, AllocationMode, SymbolData,
};
use finance_query::backtesting::{BacktestConfig, SmaCrossover};

// Deterministic synthetic candles; with live data: `chart.candles`.
fn synthetic_candles(n: usize, base: f64) -> Vec<finance_query::Candle> {
    (0..n)
        .map(|i| {
            let close = base + (i as f64 / 4.0).sin() * 8.0;
            serde_json::from_value(serde_json::json!({
                "timestamp": 1_700_000_000_i64 + i as i64 * 86_400,
                "open": close, "high": close + 1.0, "low": close - 1.0,
                "close": close, "volume": 1_000_000_i64, "adjClose": close,
            }))
            .unwrap()
        })
        .collect()
}

let config = PortfolioConfig::new(BacktestConfig::builder()
    .initial_capital(50_000.0)
    .commission_rate(0.001)
    .build()
    .unwrap()
)
.max_total_positions(3)
.allocation(AllocationMode::EqualWeight);

let symbol_data = vec![
    SymbolData::new("AAPL", synthetic_candles(500, 100.0)),
    SymbolData::new("MSFT", synthetic_candles(500, 300.0)),
    SymbolData::new("GOOGL", synthetic_candles(500, 150.0)),
];

let result = PortfolioEngine::new(config)
    .run(&symbol_data, |_sym| SmaCrossover::new(10, 50))
    .unwrap();

assert_eq!(result.symbols.len(), 3);
println!("Portfolio Return: {:.2}%", result.portfolio_metrics.total_return * 100.0);
println!("Final Equity:     ${:.2}", result.final_equity);

for (sym, sym_result) in &result.symbols {
    println!("{}: {:.2}%", sym, sym_result.metrics.total_return * 100.0);
}
```

`AllocationMode` variants:

| Mode | Description |
|------|-------------|
| `AvailableCapital` (default) | Each entry uses the sizing scheme's fraction of current buying power (equity times `max_leverage` minus gross exposure), divided by `max_leverage`; with fixed-fraction sizing that is `position_size_fraction` of buying power |
| `EqualWeight` | Split initial capital equally among position slots (the smaller of `max_total_positions` and the number of symbols, or the number of symbols when `max_total_positions` is unset) |
| `CustomWeights(HashMap<String, f64>)` | Specify weight per symbol (fractions of initial capital) |

Every mode sizes a position once, at entry. An open position is never traded back toward its target weight as prices move or other positions close.

`Tickers::backtest()` fetches charts and dividends automatically, then runs `PortfolioEngine`:

```rust no_run feature=backtesting
use finance_query::backtesting::portfolio::{PortfolioConfig, AllocationMode};
use finance_query::backtesting::{BacktestConfig, SmaCrossover};
use finance_query::{Interval, Tickers, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let tickers = Tickers::new(vec!["AAPL", "MSFT", "GOOGL"]).await?;
    let config = PortfolioConfig::new(BacktestConfig::default())
        .max_total_positions(3)
        .allocation(AllocationMode::EqualWeight);

    let result = tickers.backtest(
        Interval::OneDay,
        TimeRange::OneYear,
        Some(config),
        |_sym| SmaCrossover::new(10, 50),
    ).await?;
    Ok(())
}
```

## Available indicators

Strategy conditions can reference these indicator families (the full library of 44 `Indicator` variants is documented in [Indicators](indicators.md)):

Moving averages:
`sma`, `ema`, `wma`, `dema`, `tema`, `hma`, `vwma`, `alma`, `mcginley_dynamic`

Oscillators:
`rsi`, `stochastic`, `stochastic_rsi`, `cci`, `williams_r`, `cmo`, `momentum`, `roc`, `awesome_oscillator`, `coppock_curve`

Trend:
`macd`, `adx`, `aroon`, `supertrend`, `ichimoku`, `parabolic_sar`, `elder_ray`

Volatility:
`atr`, `true_range`, `bollinger_bands`, `keltner_channels`, `donchian_channels`, `choppiness_index`

Volume:
`obv`, `vwap`, `mfi`, `cmf`, `chaikin_oscillator`, `accumulation_distribution`, `balance_of_power`, `relative_volume`

## Available conditions

Comparisons:

- `above(other)`: Value above a threshold or another reference
- `below(other)`: Value below a threshold or another reference
- `crosses_above(other)`: Crosses from below to above a threshold or reference
- `crosses_below(other)`: Crosses from above to below a threshold or reference
- `between(lower, upper)`: Value between two thresholds, both included
- `equals(value, tolerance)`: Value within `tolerance` of `value`

Composites:

- `and(condition)`: Both conditions must be true
- `or(condition)`: Either condition must be true
- `not()`: Negate condition

Position management:

- `stop_loss(rate)`: Exit when the loss reaches `rate`, a fraction of the entry price (`0.05` is 5%)
- `take_profit(rate)`: Exit when the profit reaches `rate`, a fraction (`0.10` is 10%)
- `trailing_stop(rate)`: Exit if price retraces by `rate`, a fraction of its peak (`0.03` is 3%)
- `trailing_take_profit(rate)`: Exit if profit retraces by `rate`, a fraction

Position state:

- `has_position()`: Currently holding position
- `no_position()`: Not holding position
- `is_long()`: Currently long
- `is_short()`: Currently short
- `in_profit()`: Position is profitable
- `in_loss()`: Position is in loss

## Reference signals

Access price and indicator values in conditions:

- `price()` / `close()`: Close price
- `open()`: Open price
- `high()`: High price
- `low()`: Low price
- `volume()`: Volume
- `relative_volume(period)`: Volume relative to its trailing average
- `typical_price()`, `median_price()`: Derived bar prices
- `price_change_rate()`, `gap_rate()`, `candle_range()`, `candle_body()`: Bar shape
- `is_bullish()`, `is_bearish()`: Bar direction
- `custom(name, closure)`, `indicator(CustomIndicator)`: Your own series, see [Custom indicators](#custom-indicators)
- `constant(value)`: A fixed value

## Example: complete strategy

```rust no_run feature=backtesting
use finance_query::{Ticker, Interval, TimeRange};
use finance_query::backtesting::{StrategyBuilder, BacktestConfig};
use finance_query::backtesting::refs::*;
use finance_query::backtesting::condition::*;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;

    // Custom momentum strategy with regime filter and warmup
    let strategy = StrategyBuilder::new("Momentum with Risk Management")
        .entry(
            {
                let m = macd(12, 26, 9);
                m.line().crosses_above(m.signal())
                    .and(price().above(ema(50)))
                    .and(volume().above(sma(20)))
            }
        )
        .exit(
            {
                let m = macd(12, 26, 9);
                m.line().crosses_below(m.signal())
                    .or(stop_loss(0.08))
                    .or(take_profit(0.15))
            }
        )
        .regime_filter(price().above(sma(200)))
        .warmup(200)
        .build();

    let config = BacktestConfig::builder()
        .initial_capital(100_000.0)
        .commission_rate(0.001)
        .slippage_rate(0.0005)
        .allow_short(false)
        .build()?;

    let result = ticker.backtest(
        strategy,
        Interval::OneDay,
        TimeRange::TwoYears,
        Some(config),
    ).await?;

    println!("Backtest Results for AAPL");
    println!("=========================");
    println!("Total Return: {:.2}%",  result.metrics.total_return * 100.0);
    println!("Sharpe Ratio: {:.2?}",   result.metrics.sharpe_ratio);
    println!("Win Rate:     {:.4?}",   result.metrics.win_rate);
    println!("Total Trades: {}",      result.metrics.total_trades);
    println!("Max Drawdown: {:.2}%",  result.metrics.max_drawdown * 100.0);

    Ok(())
}
```

### Percent units

Every return and rate a backtest reports is a fraction, so `0.1652` means 16.52%. Inputs are
fractions too, named `*_rate` or `*_fraction` (`stop_loss_rate(0.05)` is 5%). The one
exception is `ulcer_index_percent`, which is 0-100 by definition.

| Field | Unit |
|-------|------|
| `total_return`, `annualized_return`, `annualized_volatility` | fraction |
| `avg_trade_return`, `avg_win_return`, `avg_loss_return` | fraction |
| `Trade::net_return` | fraction |
| `price_change_rate()`, `gap_rate()` | fraction |
| `BenchmarkMetrics::benchmark_return`, `buy_and_hold_return`, `jensens_alpha`, `tracking_error` | fraction |
| `max_drawdown`, `EquityPoint::drawdown` | fraction |
| `MonteCarloResult::total_return_dist`, `max_drawdown` | fraction |
| `win_rate`, `time_in_market` | fraction |
| `Position::bracket_*_rate`, `BacktestConfig` `*_rate` and `*_fraction` | fraction |
| `ulcer_index_percent` | percent (0-100) |

`ComparisonRow` carries the same units as the `PerformanceMetrics` field of the
same name. `largest_win` and `largest_loss` are currency amounts. Sharpe,
Sortino, Calmar, recovery factor and the other ratios are unit-free.

## DataFrame export

With the `dataframe` feature enabled, a `BacktestResult` converts to Polars DataFrames for analysis:

| Method | Rows | Columns |
|--------|------|---------|
| `equity_dataframe()` | One per bar | `timestamp`, `equity`, `drawdown` |
| `trades_dataframe()` | One per trade | `side` (`long`/`short`), `entry_timestamp`, `exit_timestamp`, `entry_price`, `exit_price`, `quantity`, `entry_quantity`, `commission`, `transaction_tax`, `pnl`, `net_return`, `dividend_income`, `unreinvested_dividends`, `financing_cost`, `is_partial`, `scale_sequence` |
| `signals_dataframe()` | One per signal | `timestamp`, `price`, `direction`, `strength`, `reason`, `executed` |
| `metrics.to_dataframe()` | One | One column per `PerformanceMetrics` field |

Timestamps become `Datetime(us, UTC)` columns, and enum fields such as `side` and `direction` become lowercase snake_case Polars `Enum` columns (see [Enum columns](dataframe.md#enum-columns)).

```rust no_run feature=backtesting,dataframe
use finance_query::backtesting::SmaCrossover;
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let result = ticker.backtest(
        SmaCrossover::new(10, 20),
        Interval::OneDay,
        TimeRange::OneYear,
        None,
    ).await?;

    let equity = result.equity_dataframe()?;
    let trades = result.trades_dataframe()?;
    let signals = result.signals_dataframe()?;
    let metrics = result.metrics.to_dataframe()?;

    println!("{} bars, {} trades, {} signals", equity.height(), trades.height(), signals.height());
    println!("{}", metrics);
    Ok(())
}
```

## Best practices

!!! tip "Strategy design"
    - Validate strategies on different intervals and date ranges to avoid overfitting
    - Set realistic commission, slippage, and position sizing
    - Avoid lookahead bias: use only data that would have been available at the time of each trade
    - Use walk-forward testing on out-of-sample data to check that the strategy generalizes
    - Prefer several confirming signals over a single-indicator strategy

    ```rust no_run feature=backtesting
    use finance_query::backtesting::{BacktestConfig, StrategyBuilder};
    use finance_query::backtesting::refs::*;
    use finance_query::backtesting::condition::*;
    use finance_query::{Interval, Ticker, TimeRange};

    #[tokio::main]
    async fn main() -> Result<(), Box<dyn std::error::Error>> {
        // Good: Realistic configuration with multiple confirmations
        let config = BacktestConfig::builder()
            .initial_capital(10_000.0)
            .commission_rate(0.001)        // 0.1% per trade (realistic for retail)
            .slippage_rate(0.0005)         // 0.05% slippage
            .allow_short(false)           // Match your actual trading permissions
            .build()?;

        let strategy = StrategyBuilder::new("Validated Strategy")
            .entry(
                rsi(14).crosses_below(30.0)
                    .and(price().above(sma(200)))  // Trend filter
                    .and(volume().above(sma(20)))   // Volume confirmation
            )
            .exit(
                rsi(14).crosses_above(70.0)
                    .or(stop_loss(0.05))               // Risk management
                    .or(take_profit(0.15))
            )
            .build();

        let ticker = Ticker::new("AAPL").await?;
        let result = ticker.backtest(strategy, Interval::OneDay, TimeRange::OneYear, Some(config)).await?;
        Ok(())
    }
    ```

!!! warning "Common pitfalls"
    - Overfitting: strategies that work perfectly on historical data often fail in live trading. Use simple rules and validate on multiple periods.
    - Ignoring costs: commission and slippage reduce returns, especially for high-frequency strategies.
    - Position sizing: the default 100% capital allocation is aggressive. Consider smaller position sizes.
    - Leverage: set `margin_interest_rate` and `short_borrow_rate` whenever `max_leverage` is above `1.0`. Leverage with no financing cost overstates any positive edge, and a levered position can be liquidated by a margin call on a bar its own stop never reached.
    - Survivor bias: backtesting on current index constituents ignores delisted and bankrupt companies.
    - Data quality: Yahoo Finance data may have gaps or inaccuracies. Validate important results.

## Next steps

- [Technical Indicators](indicators.md) - Complete reference for all 44 `Indicator` variants
- [Ticker API](ticker.md) - Fetch historical data and run single-symbol backtests
- [Batch Tickers](tickers.md) - Portfolio backtesting across multiple symbols
- [Risk Analytics](risk.md) - Standalone VaR, Sharpe, and drawdown metrics
- [DataFrame Support](dataframe.md) - Analyze backtest results in Polars DataFrames

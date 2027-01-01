# Risk analytics

!!! abstract "Cargo Docs"
    [docs.rs/finance-query: risk](https://docs.rs/finance-query/latest/finance_query/risk/index.html)

!!! info "Feature flag required"
    Enable the `risk` feature.
    ```toml
    finance-query = { version = "...", features = ["risk"] }
    ```

The `risk` module computes portfolio risk metrics from historical price data: Value at Risk, Sharpe/Sortino/Calmar ratios, beta, and maximum drawdown. All metrics are available through the `Ticker` API or as standalone functions.

Code blocks on this page are compiled as generated tests by
`cargo soothfast docs gen-tests`, and the ones that need no network also run.
A `soothfast:bind` marker ties the field table to `RiskSummary`, and
`soothfast:claim` markers tie the performance statements to measurements.
CI checks both on every run.

## Via Ticker

```rust no_run feature=risk
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;

    // Risk summary over the past year vs S&P 500 as benchmark
    let summary = ticker.risk(Interval::OneDay, TimeRange::OneYear, Some("^GSPC")).await?;

    // Without a benchmark (beta will be None)
    let summary = ticker.risk(Interval::OneDay, TimeRange::OneYear, None).await?;
    Ok(())
}
```

## `RiskSummary` fields

<!-- soothfast:bind finance_query::risk::RiskSummary -->

| Field | Type | Description |
|-------|------|-------------|
| `var_95` | `Option<f64>` | Historical one-bar VaR at 95% confidence (positive loss fraction); `None` without returns |
| `var_99` | `Option<f64>` | Historical one-bar VaR at 99% confidence; `None` without returns |
| `parametric_var_95` | `Option<f64>` | Parametric one-bar VaR at 95% (assumes normal distribution); `None` with fewer than 2 returns |
| `cvar_95` | `Option<f64>` | Historical one-bar Conditional VaR (Expected Shortfall) at 95%: the average loss in the worst 5% of bars; `None` without returns |
| `cvar_99` | `Option<f64>` | Historical one-bar Conditional VaR at 99%; `None` without returns |
| `parametric_cvar_95` | `Option<f64>` | Parametric one-bar Conditional VaR at 95% (assumes normal distribution); `None` with fewer than 2 returns |
| `omega_ratio` | `Option<f64>` | Omega ratio at a 0.0 threshold; `None` without returns or when unbounded (no losing periods and at least one gain) |
| `kelly_criterion` | `Option<f64>` | Kelly Criterion: the optimal fraction of capital to risk, with flat periods counted as neither a win nor a loss; `None` without returns or when unbounded (no losing periods and positive wins) |
| `sharpe_ratio` | `Option<f64>` | Annualised Sharpe ratio (risk-free rate = 0, annualised for the chart interval and the asset's trading calendar, 252 periods a year for daily equity candles); `None` if fewer than 2 periods or zero volatility |
| `sortino_ratio` | `Option<f64>` | Annualised Sortino ratio (penalises downside only); `None` if fewer than 2 periods or zero downside deviation |
| `calmar_ratio` | `Option<f64>` | Calmar ratio (annualised return / max drawdown); `None` if drawdown is zero |
| `beta` | `Option<f64>` | Beta vs benchmark; `None` if no benchmark provided or insufficient data |
| `max_drawdown` | `f64` | Maximum drawdown as a positive fraction (e.g., `0.30` = 30%); `0.0` when there is no drawdown |
| `max_drawdown_recovery_periods` | `Option<u64>` | Trading periods to recover from max drawdown; `None` if no recovery in window |
| `ulcer_index_percent` | `f64` | Ulcer Index: RMS drawdown depth as a percentage (0 to 100), which penalises both depth and duration |
| `information_ratio` | `Option<f64>` | Information ratio vs benchmark; `None` without a benchmark, with insufficient data, or when tracking error is zero |
| `tracking_error` | `Option<f64>` | Annualised tracking error vs benchmark, on the sparser of the two calendars; `None` without a benchmark or with insufficient data |

<!-- /soothfast:bind -->

## Example: full risk report

```rust no_run feature=risk covers=finance_query::risk::RiskSummary
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("NVDA").await?;
    let risk = ticker.risk(Interval::OneDay, TimeRange::TwoYears, Some("^GSPC")).await?;

    println!("=== Risk Report: NVDA (2Y daily) ===");
    if let (Some(var_95), Some(var_99)) = (risk.var_95, risk.var_99) {
        println!("VaR 95%:       {:.2}%", var_95 * 100.0);
        println!("VaR 99%:       {:.2}%", var_99 * 100.0);
    }
    if let Some(var_95) = risk.parametric_var_95 {
        println!("Param VaR 95%: {:.2}%", var_95 * 100.0);
    }
    println!("Max Drawdown:  {:.2}%", risk.max_drawdown * 100.0);

    if let Some(periods) = risk.max_drawdown_recovery_periods {
        println!("Recovery:      {} trading days", periods);
    } else {
        println!("Recovery:      no full recovery in window");
    }

    if let Some(sharpe) = risk.sharpe_ratio {
        println!("Sharpe:        {:.2}", sharpe);
    }
    if let Some(sortino) = risk.sortino_ratio {
        println!("Sortino:       {:.2}", sortino);
    }
    if let Some(calmar) = risk.calmar_ratio {
        println!("Calmar:        {:.2}", calmar);
    }
    if let Some(beta) = risk.beta {
        println!("Beta (vs SPX): {:.2}", beta);
    }
    Ok(())
}
```

## Standalone functions

The individual metric functions are available in `finance_query::risk` for direct use on raw return series. This example needs no network and runs as a real test:

```rust capture-output feature=risk covers=finance_query::risk_sharpe,finance_query::risk_sortino,finance_query::risk_parametric_var,finance_query::risk_beta,finance_query::risk_historical_var
use finance_query::risk::{
    beta, calmar_ratio, historical_var, max_drawdown, parametric_var, sharpe_ratio,
    sortino_ratio,
};

// Close-to-close simple returns; real code would derive these from chart data.
let returns: Vec<f64> = (0..252).map(|i| ((i % 7) as f64 - 3.0) / 100.0).collect();
let benchmark_returns: Vec<f64> = (0..252).map(|i| ((i % 5) as f64 - 2.0) / 100.0).collect();

// Value at Risk (positive loss fractions)
let var_95 = historical_var(&returns, 0.95).unwrap();
let var_99 = historical_var(&returns, 0.99).unwrap();
let pvar = parametric_var(&returns, 0.95).unwrap();
assert!(var_95 > 0.0 && var_99 >= var_95);

// Risk-adjusted returns (annualised, rf=0, 252 trading days). `None` only
// for a degenerate all-zero-variance series, so it's safe to unwrap here.
let sharpe = sharpe_ratio(&returns, 0.0, 252.0).unwrap();
let sortino = sortino_ratio(&returns, 0.0, 252.0).unwrap();

// Max drawdown & Calmar
let dd = max_drawdown(&returns);
// dd.max_drawdown: f64 (positive fraction)
// dd.recovery_periods: Option<u64>
let total_return = 0.25; // cumulative return over the period
let years = returns.len() as f64 / 252.0;
let calmar = calmar_ratio(total_return, years, dd.max_drawdown).unwrap();

// Beta
let b = beta(&returns, &benchmark_returns).unwrap();

println!("VaR 95%/99%: {var_95:.4} / {var_99:.4}   parametric VaR 95%: {pvar:.4}");
println!("Sharpe: {sharpe:.4}   Sortino: {sortino:.4}   Calmar: {calmar:.4}");
println!("Max drawdown: {:.4}   Beta: {b:.4}", dd.max_drawdown);
```

```text soothfast-output
VaR 95%/99%: 0.0300 / 0.0300   parametric VaR 95%: 0.0330
Sharpe: -0.0000   Sortino: -0.0000   Calmar: 2.4056
Max drawdown: 0.1039   Beta: 0.0059
```

<!-- soothfast:claim finance_query::risk_sharpe.alloc.allocs <= 0 -->
<!-- soothfast:claim finance_query::risk_sortino.alloc.allocs <= 0 -->
<!-- soothfast:claim finance_query::risk_parametric_var.alloc.allocs <= 0 -->
<!-- soothfast:claim finance_query::risk_beta.alloc.allocs <= 0 -->
<!-- soothfast:claim finance_query::risk_beta.perfcnt.instructions < 410000 -->
`sharpe_ratio`, `sortino_ratio`, `parametric_var`, and `beta` fold over the
input slices without copying, so they make zero allocations, and `beta` costs
under 410 thousand CPU instructions.

<!-- soothfast:claim finance_query::risk_historical_var.alloc.allocs <= 2 -->
`historical_var` makes at most two allocations regardless of input size (the
sorted working copy and the stable sort's scratch buffer), and its runtime
grows as O(n log n), which a measured size sweep from 1,000 to 100,000
returns verifies.

## Metric definitions

Value at Risk (VaR) is the loss exceeded with probability `1 - confidence` over one bar of the chart interval: one day for daily candles, one hour for hourly candles. Conditional VaR (Expected Shortfall) is the average loss beyond that point. Both are positive loss fractions.

- Historical VaR is computed from the empirical return distribution, with no distributional assumption. The tail holds the `k = ceil(n * (1 - confidence))` worst of `n` returns, at least one. VaR is the loss of the `k`-th worst return, and historical CVaR is the mean loss of those `k` returns.
- Parametric VaR assumes normally distributed returns and uses their mean and standard deviation, with the normal quantile from Wichura's algorithm AS241.

<!-- soothfast:bind finance_query::risk::sharpe_ratio -->
The Sharpe ratio is `(mean_return - rf) / std_dev * sqrt(periods_per_year)`. Higher is better, and it penalises all volatility equally.
<!-- /soothfast:bind -->

The Sortino ratio is like Sharpe but penalises only downside returns, which suits skewed return distributions better. Its downside deviation is the square root of the sum of `min(r - rf, 0)^2` over all `n` returns, divided by `n`, as Sortino and Price define it.

Sharpe, Sortino, Calmar, information ratio and tracking error are annualised by the number of bars in a year for the chart interval and the asset's trading calendar: 252 trading days of 6.5 hours for equities and indices, 252 days of 23 hours for futures and commodities, 260 days of 24 hours for forex, and 365 days of 24 hours for crypto. Five-day bars use a fifth of the calendar's trading days (50.4 a year for equities), and weekly, monthly and quarterly bars use 52, 12 and 4 periods a year. `Ticker::risk` reads the calendar from the chart's instrument type: crypto, currency pairs, futures and commodities get their own, everything else, including a chart whose provider does not report an instrument type, the exchange calendar. Information ratio and tracking error pair returns only on bars both series trade, so they use the sparser of the symbol's and the benchmark's calendars: 252 days for daily crypto against an equity index.

The Calmar ratio is `annualised_return / max_drawdown`, the return per unit of drawdown risk.

<!-- soothfast:bind finance_query::risk::beta -->
Beta is the covariance of returns with the benchmark divided by the benchmark variance. A beta > 1 means the asset amplifies market moves.
<!-- /soothfast:bind -->

Maximum drawdown is the largest peak-to-trough decline in the return series, expressed as a positive fraction. `max_drawdown` returns `0.0` with no recovery period when there is no drawdown, and `max_drawdown_span` returns `None`.

## Next steps

- [Ticker API](ticker.md) - Full Ticker method reference including `risk()`
- [Backtesting](backtesting.md) - Strategy testing with built-in risk metrics
- [Indicators](indicators.md) - Technical indicators that inform risk assessment

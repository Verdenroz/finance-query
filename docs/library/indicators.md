# Indicators

!!! abstract "Cargo Docs"
    [docs.rs/finance-query: indicators](https://docs.rs/finance-query/latest/finance_query/indicators/index.html)

Calculate technical indicators and 20 candlestick patterns from historical price data. The `Indicator` enum has 44 variants, and the summary reports 56 values, some of them composites such as MACD or Bollinger Bands.

## Enable feature

Add the `indicators` feature to your `Cargo.toml`:

```toml
[dependencies]
finance-query = { version = "4.0.0-rc.3", features = ["indicators"] }
```

Or enable it alongside other features:

```toml
[dependencies]
finance-query = { version = "4.0.0-rc.3", features = ["dataframe", "indicators"] }
```

## Getting started

Fetch indicators for a symbol:

```rust no_run feature=indicators
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let indicators = ticker.indicators(Interval::OneDay, TimeRange::ThreeMonths).await?;

    println!("RSI(14): {:?}", indicators.rsi_14);
    println!("SMA(200): {:?}", indicators.sma_200);
    println!("MACD: {:?}", indicators.macd);
    Ok(())
}
```

## Four ways to calculate indicators

Each approach suits a different use case:

!!! tip "Decision matrix"

    | Approach | Use case | Custom periods | Data source | Caching |
    |----------|----------|----------------|-------------|---------|
    | Summary API | Multiple indicators, dashboards | No, fixed only | Automatic | Yes |
    | Chart methods | Few indicators, custom periods | Yes | Chart data | No |
    | `Ticker::indicator` | One indicator of any kind, custom parameters | Yes | Automatic | No |
    | Direct functions | Advanced, backtesting, custom data | Yes | Any Vec<f64> | No |


### 1. Summary API

Get all indicators pre-calculated with standard periods. Best for dashboards and analysis requiring many indicators.

```rust no_run feature=indicators
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let indicators = ticker.indicators(Interval::OneDay, TimeRange::ThreeMonths).await?;

    // All indicators calculated at once with standard periods
    println!("RSI(14): {:?}", indicators.rsi_14);
    println!("SMA(200): {:?}", indicators.sma_200);
    println!("MACD: {:?}", indicators.macd);
    Ok(())
}
```

### 2. Chart extension methods

Call indicators directly on chart data with custom periods. Best when you need specific periods or a few indicators.

```rust no_run feature=indicators
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let chart = ticker.chart(Interval::OneDay, TimeRange::ThreeMonths).await?;

    // Calculate indicators with custom periods
    let sma_15 = chart.sma(15)?;           // Custom period: 15
    let rsi_21 = chart.rsi(21)?;          // Custom period: 21
    let macd = chart.macd(12, 26, 9)?;    // Custom MACD parameters

    // Access the last value
    if let Some(&last_sma) = sma_15.last().and_then(|v| v.as_ref()) {
        println!("Latest SMA(15): {:.2}", last_sma);
    }

    // Candlestick patterns (same chart, no extra request)
    let signals = chart.patterns();
    Ok(())
}
```

`Chart` has a method for `sma`, `ema`, `rsi`, `macd`, `bollinger_bands` and `atr`, plus `patterns`, the pivot, Heikin-Ashi, ZigZag and Fibonacci helpers, and `custom` for your own `CustomIndicator`. Every indicator returns `IndicatorError::InsufficientData` when the series is too short for its first value, and `sma` and `ema` return an error for a zero period. Any other indicator goes through `Ticker::indicator`.

`Chart::custom` runs a `CustomIndicator` over the chart's candles. A single series comes back as `output.primary()`, and a multi-output indicator built with `IndicatorOutput::multi` exposes each series through `output.output("name")`:

```rust no_run feature=indicators
use finance_query::indicators::{self, CustomIndicator, IndicatorInput, IndicatorOutput};
use finance_query::{Interval, Ticker, TimeRange};

struct HighLowRange;

impl CustomIndicator for HighLowRange {
    fn key(&self) -> String {
        "high_low_range".to_string()
    }

    fn compute(&self, input: &IndicatorInput<'_>) -> indicators::Result<IndicatorOutput> {
        let range = input.candles().iter().map(|c| Some(c.high - c.low)).collect::<Vec<_>>();
        Ok(range.into())
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let chart = ticker.chart(Interval::OneDay, TimeRange::ThreeMonths).await?;
    let output = chart.custom(&HighLowRange)?;
    println!("{:?}", output.primary().and_then(|series| series.last()));
    Ok(())
}
```

### 3. A single indicator with `Ticker::indicator`

`Ticker::indicator` computes one `Indicator` over a chart it fetches itself and returns an `IndicatorResult`. Build the `Indicator` with its constructor, such as `Indicator::sma(20)` or `Indicator::macd(12, 26, 9)`:

```rust no_run feature=indicators
use finance_query::indicators::{Indicator, IndicatorResult};
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let result = ticker
        .indicator(Indicator::macd(12, 26, 9), Interval::OneDay, TimeRange::ThreeMonths)
        .await?;

    if let IndicatorResult::Macd(macd) = result {
        println!("{:?}", macd.histogram.last());
    }
    Ok(())
}
```

The result is not cached; the underlying chart is.

### 4. Direct indicator functions

Call raw indicator functions on price arrays. Best for custom data sources, backtesting, or advanced use cases. Because they run on plain `Vec<f64>` data, this example needs no network and runs as a real test:

```rust capture-output feature=indicators covers=finance_query::indicators::MacdResult
use finance_query::indicators::{macd, rsi, sma};

// Any price series works; with live data use the Chart convenience
// methods: chart.close_prices(), chart.high_prices(), chart.low_prices()
let closes: Vec<f64> = (0..300)
    .map(|i| 100.0 + (i as f64 / 4.0).sin() * 8.0)
    .collect();

// Calculate indicators directly
let sma_25 = sma(&closes, 25).unwrap(); // Returns Result<Vec<Option<f64>>>
let rsi_10 = rsi(&closes, 10).unwrap(); // Returns Result<Vec<Option<f64>>>
let macd_result = macd(&closes, 12, 26, 9).unwrap(); // Returns Result<MacdResult>

// Output is always aligned with the input: one slot per bar
assert_eq!(sma_25.len(), closes.len());

// Access results
if let Some(&last_rsi) = rsi_10.last().and_then(|v| v.as_ref()) {
    println!("RSI(10): {:.2}", last_rsi);
}

// MACD returns a struct with three series
if let Some(&last_macd) = macd_result.line.last().and_then(|v| v.as_ref()) {
    println!("MACD Line: {:.4}", last_macd);
}
```

```text soothfast-output
RSI(10): 41.41
MACD Line: -2.1479
```

### Working with compound indicators

Some indicators return multiple series in a result struct. This example uses them with direct functions and also runs as a real test:

```rust capture-output feature=indicators covers=finance_query::indicators::BollingerBandsResult
use finance_query::indicators::{bollinger_bands, macd, stochastic};

// Synthetic OHLC series; with live data: chart.close_prices() etc.
let closes: Vec<f64> = (0..300)
    .map(|i| 100.0 + (i as f64 / 4.0).sin() * 8.0)
    .collect();
let highs: Vec<f64> = closes.iter().map(|c| c + 1.0).collect();
let lows: Vec<f64> = closes.iter().map(|c| c - 1.0).collect();

// Bollinger Bands - returns BollingerBandsResult struct
let bb = bollinger_bands(&closes, 20, 2.0).unwrap();
assert_eq!(bb.upper.len(), closes.len());
if let (Some(upper), Some(middle), Some(lower)) = (
    bb.upper.last().copied().flatten(),
    bb.middle.last().copied().flatten(),
    bb.lower.last().copied().flatten(),
) {
    println!(
        "BB: Upper={:.2}, Middle={:.2}, Lower={:.2}",
        upper, middle, lower
    );
}

// Stochastic Oscillator - returns StochasticResult struct
// Args: k_period, k_slow (1 = no smoothing), d_period
let stoch = stochastic(&highs, &lows, &closes, 14, 1, 3).unwrap();
if let (Some(k), Some(d)) = (
    stoch.k.last().copied().flatten(),
    stoch.d.last().copied().flatten(),
) {
    println!("Stochastic: %K={:.2}, %D={:.2}", k, d);
}

// MACD - returns MacdResult struct
let macd_data = macd(&closes, 12, 26, 9).unwrap();
if let (Some(line), Some(signal), Some(hist)) = (
    macd_data.line.last().copied().flatten(),
    macd_data.signal.last().copied().flatten(),
    macd_data.histogram.last().copied().flatten(),
) {
    println!(
        "MACD: Line={:.4}, Signal={:.4}, Histogram={:.4}",
        line, signal, hist
    );
}
```

```text soothfast-output
BB: Upper=112.10, Middle=99.77, Lower=87.45
Stochastic: %K=26.80, %D=17.53
MACD: Line=-2.1479, Signal=-1.4324, Histogram=-0.7155
```

### Available result structs

Direct indicator functions return these result types:

<!-- soothfast:bind finance_query::indicators::MacdResult -->
<!-- soothfast:bind finance_query::indicators::BollingerBandsResult -->

- Simple indicators (SMA, EMA, RSI, ATR): `Vec<Option<f64>>`
- MACD: `MacdResult { line, signal, histogram }`
- Bollinger Bands: `BollingerBandsResult { upper, middle, lower }`
- Stochastic: `StochasticResult { k, d }`
- Aroon: `AroonResult { up, down }`
- SuperTrend: `SupertrendResult { value, is_uptrend }`
- Ichimoku: `IchimokuResult { conversion_line, base_line, leading_span_a, leading_span_b, lagging_span }`
- Keltner Channels: `KeltnerChannelsResult { upper, middle, lower }`
- Donchian Channels: `DonchianChannelsResult { upper, middle, lower }`
- Elder Ray: `ElderRayResult { bull_power, bear_power }`

<!-- /soothfast:bind -->
<!-- /soothfast:bind -->

## Available indicators

The summary reports each indicator as an `Option`, which is `None` when there is insufficient data to calculate. The direct functions, the chart methods and `Ticker::indicator` return a full series instead, with `None` in every slot before the indicator is defined.

### Moving averages

Simple, exponential, and specialized moving averages for trend identification.

Simple Moving Averages (SMA):
`sma_10`, `sma_20`, `sma_50`, `sma_100`, `sma_200`

Exponential Moving Averages (EMA):
`ema_10`, `ema_20`, `ema_50`, `ema_100`, `ema_200`

Weighted Moving Averages (WMA):
`wma_10`, `wma_20`, `wma_50`, `wma_100`, `wma_200`

Other moving averages:

- `dema_20`: Double Exponential Moving Average
- `tema_20`: Triple Exponential Moving Average
- `hma_20`: Hull Moving Average
- `vwma_20`: Volume Weighted Moving Average
- `alma_9`: Arnaud Legoux Moving Average
- `mcginley_dynamic_20`: McGinley Dynamic

### Momentum oscillators

Measure rate of change and momentum for entry/exit signals.

- `rsi_14`: Relative Strength Index
- `stochastic`: Stochastic Oscillator (K and D lines)
- `stochastic_rsi`: Stochastic RSI
- `cci_20`: Commodity Channel Index
- `williams_r_14`: Williams %R
- `roc_12`: Rate of Change
- `momentum_10`: Momentum
- `cmo_14`: Chande Momentum Oscillator
- `awesome_oscillator`: Bill Williams Awesome Oscillator
- `coppock_curve`: Coppock Curve

<!-- soothfast:claim finance_query::ind_momentum.perfcnt.instructions < 1700000 -->
The momentum-family regression bench (`benches/soothfast.rs`, group `indicators`) computes 11 momentum indicators over 1,000 candles in under 1.7 million CPU instructions. CI checks this claim against measurements.

### Trend indicators

Identify trend direction and strength.

- `macd`: MACD (line, signal, histogram)
- `adx_14`: Average Directional Index
- `aroon`: Aroon Up/Down
- `supertrend`: Supertrend (value, trend direction)
- `ichimoku`: Ichimoku Cloud (multiple components)
- `parabolic_sar`: Parabolic SAR
- `elder_ray`: Elder Ray Index (bull power, bear power)

### Volatility indicators

Measure price volatility and support/resistance levels.

- `bollinger_bands`: Bollinger Bands (upper, middle, lower)
- `keltner_channels`: Keltner Channels (upper, middle, lower)
- `donchian_channels`: Donchian Channels (upper, middle, lower)
- `atr_14`: Average True Range
- `true_range`: True Range (raw)
- `choppiness_index_14`: Choppiness Index

### Volume indicators

Analyze volume patterns and accumulation/distribution.

- `obv`: On-Balance Volume
- `mfi_14`: Money Flow Index
- `cmf_20`: Chaikin Money Flow
- `chaikin_oscillator`: Chaikin Oscillator
- `accumulation_distribution`: Accumulation/Distribution Line
- `vwap`: Volume Weighted Average Price
- `balance_of_power`: Balance of Power

### Price structure

Support levels, swing points and transformed candles.

- `pivot_points`: Classic pivot, resistance and support levels
- `fibonacci_pivot_points`: Pivot points on Fibonacci ratios
- `heikin_ashi`: The latest Heikin-Ashi candle
- `zigzag_last_pivot`: The latest ZigZag point (5% reversal), the unconfirmed extreme of the swing in progress
- `fibonacci_retracement_50`: Fibonacci retracement levels over a 50-bar window

### Conventions

- `Indicator::warmup_bars` is the index of the first bar where every output of the indicator is defined, plus one. MACD's is `slow + signal - 1`, the fewest bars it accepts.
- `sma` and `vwma` return `None` for a window that holds a NaN or infinite input, and compute later windows normally.
- RSI and MFI read 100 for a window with no losses or no negative money flow, a flat window included. Stochastic %K reads 50 and Williams %R reads -50 when the window's highest high equals its lowest low.
- ATR seeds with the mean true range of the first `period` bars, taking high minus low for the first bar, so its first value is at index `period - 1`. TA-Lib starts one bar later.
- CMO sums gains and losses over the window without smoothing, as Chande defined it. TA-Lib applies Wilder smoothing.
- Aroon looks back over the current bar and the `period` bars before it, so each line ranges from 0 to 100.
- Parabolic SAR follows Wilder's rules. The trend starts long when the second close is above the first, the first value is at index 2, the SAR never enters the two prior bars' range, and the trend reverses when a bar's low (long) or high (short) reaches the SAR. TA-Lib picks the starting trend from the first two bars' directional movement and starts one bar earlier.
- VWAP accumulates from the first bar of the series with no session reset. Pass one session's bars for a session VWAP.
- ZigZag's threshold is a fraction: 0.05 means 5%. Every point but the last is confirmed by a reversal of at least that size. The last point is the extreme of the swing still in progress and moves while that swing extends.
- Ichimoku stores a leading span value computed at bar `i` at index `i + displacement`; TradingView plots it one bar earlier. The lagging span at index `j` holds `close[j + lagging]`, so its last `lagging` slots are `None` and the summary's `lagging_span` is the latest close.

## Candlestick patterns

Detect 20 classic candlestick patterns across an entire chart in one call. On a fetched chart use the extension method `chart.patterns()`; the underlying `patterns()` function works on any candle slice, so this example runs as a real test on synthetic data:

```rust capture-output feature=indicators covers=finance_query::ind_patterns
use finance_query::indicators::patterns;
use finance_query::{Candle, init};

// Deterministic synthetic candles. `Candle` is #[non_exhaustive] outside
// the crate, so build it with `init!`. With live data: chart.candles.
fn synthetic_candles(n: usize) -> Vec<Candle> {
    let mut prev = 100.0_f64;
    (0..n)
        .map(|i| {
            let close = 100.0 + (i as f64 / 3.0).sin() * 6.0 + (i as f64 / 17.0).cos() * 2.0;
            let open = prev;
            prev = close;
            init!(Candle {
                timestamp: 1_700_000_000_i64 + i as i64 * 86_400,
                open,
                high: open.max(close) + 0.5,
                low: open.min(close) - 0.5,
                close,
                volume: 1_000_000.0,
                adj_close: Some(close),
                ..Default::default()
            })
        })
        .collect()
}

let candles = synthetic_candles(1000);

// Equivalent to `chart.patterns()` on a fetched chart
let signals = patterns(&candles);

// Output is always aligned: one Option<CandlePattern> slot per candle
assert_eq!(signals.len(), candles.len());

// Each slot is Some(pattern) or None; iterate with candles for context
for (candle, pattern) in candles.iter().zip(signals.iter()).take(60) {
    if let Some(p) = pattern {
        println!(
            "timestamp={}: {:?} ({:?})",
            candle.timestamp,
            p,
            p.sentiment()
        );
    }
}
```

```text soothfast-output
timestamp=1700432000: SpinningTop (Neutral)
timestamp=1700518400: TweezerTop (Bearish)
timestamp=1701296000: TweezerBottom (Bullish)
timestamp=1702073600: TweezerTop (Bearish)
timestamp=1702937600: TweezerBottom (Bullish)
timestamp=1703715200: TweezerTop (Bearish)
timestamp=1704492800: SpinningTop (Neutral)
timestamp=1704579200: TweezerBottom (Bullish)
```

<!-- soothfast:claim finance_query::ind_patterns.perfcnt.instructions < 1800000 -->
<!-- soothfast:claim finance_query::ind_patterns.alloc.allocs <= 1 -->
The scan makes exactly one allocation, the output vector, regardless of how many patterns fire.

Pattern catalogue:

<!-- soothfast:bind finance_query::CandlePattern -->

| Bars | Pattern | Signal |
|------|---------|--------|
| 3 | `MorningStar` | Bullish reversal |
| 3 | `EveningStar` | Bearish reversal |
| 3 | `ThreeWhiteSoldiers` | Bullish continuation |
| 3 | `ThreeBlackCrows` | Bearish continuation |
| 2 | `BullishEngulfing` | Bullish reversal |
| 2 | `BearishEngulfing` | Bearish reversal |
| 2 | `BullishHarami` | Bullish reversal |
| 2 | `BearishHarami` | Bearish reversal |
| 2 | `PiercingLine` | Bullish reversal |
| 2 | `DarkCloudCover` | Bearish reversal |
| 2 | `TweezerBottom` | Bullish reversal at support |
| 2 | `TweezerTop` | Bearish reversal at resistance |
| 1 | `Hammer` | Bullish reversal (requires prior downtrend) |
| 1 | `InvertedHammer` | Bullish reversal (requires prior downtrend) |
| 1 | `HangingMan` | Bearish reversal (requires prior uptrend) |
| 1 | `ShootingStar` | Bearish reversal (requires prior uptrend) |
| 1 | `BullishMarubozu` | Bullish momentum |
| 1 | `BearishMarubozu` | Bearish momentum |
| 1 | `Doji` | Indecision |
| 1 | `SpinningTop` | Indecision |

<!-- /soothfast:bind -->

Design notes:

- A three-bar pattern wins over a two-bar pattern, which wins over a one-bar pattern. Each candle slot holds at most one pattern.
- `Hammer` / `HangingMan` and `InvertedHammer` / `ShootingStar` are the same physical shape. The prior 3-bar trend determines which label is assigned.
- A Harami Cross, a Doji inside a large body, is classified as `BullishHarami` / `BearishHarami`. It is the stronger variant by Nison's definition, so it has no separate variant.
- A `Doji` has a body of at most 5% of its range, or no range at all. Wick placement is not checked.
- `PiercingLine` opens below the prior close and closes above the prior body's midpoint but below the prior open. `DarkCloudCover` mirrors it. The classic definitions open beyond the prior low or high instead of the prior close.
- The output is always a `Vec<Option<CandlePattern>>` of the same length as the input candle slice.

### Using PatternSentiment

Every pattern maps to a `PatternSentiment` (`Bullish`, `Bearish`, or `Neutral`), so signal vectors can be summarized without matching on individual variants. This example runs as a real test:

```rust capture-output feature=indicators covers=finance_query::CandlePattern
use finance_query::indicators::{CandlePattern, PatternSentiment};

// `signals` has the shape returned by `patterns()` / `chart.patterns()`
let signals = [
    Some(CandlePattern::BullishEngulfing),
    None,
    Some(CandlePattern::ShootingStar),
    Some(CandlePattern::Doji),
];

let bullish = signals
    .iter()
    .filter(|s| {
        s.map(|p| p.sentiment() == PatternSentiment::Bullish)
            .unwrap_or(false)
    })
    .count();

let bearish = signals
    .iter()
    .filter(|s| {
        s.map(|p| p.sentiment() == PatternSentiment::Bearish)
            .unwrap_or(false)
    })
    .count();

// Doji is Neutral: counted in neither bucket
assert_eq!((bullish, bearish), (1, 1));
println!("Bull/Bear ratio: {}/{}", bullish, bearish);
```

```text soothfast-output
Bull/Bear ratio: 1/1
```

### Combining patterns with indicators

```rust no_run feature=indicators
use finance_query::indicators::PatternSentiment;
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let chart = ticker.chart(Interval::OneDay, TimeRange::ThreeMonths).await?;
    let rsi = chart.rsi(14)?;
    let signals = chart.patterns();

    // Find bars where RSI is oversold AND a bullish pattern just completed
    for (i, (pattern, rsi_val)) in signals.iter().zip(rsi.iter()).enumerate() {
        let is_bullish_pattern = pattern
            .map(|p| p.sentiment() == PatternSentiment::Bullish)
            .unwrap_or(false);
        let is_oversold = rsi_val.map(|r| r < 30.0).unwrap_or(false);

        if is_bullish_pattern && is_oversold {
            println!(
                "Strong buy signal at bar {}: {:?} with RSI={:.1}",
                i,
                pattern.unwrap(),
                rsi_val.unwrap()
            );
        }
    }
    Ok(())
}
```

## Working with indicator results

Simple indicators return `Option<f64>`, and compound indicators return struct types:

```rust no_run feature=indicators
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let indicators = ticker.indicators(Interval::OneDay, TimeRange::ThreeMonths).await?;

    // Simple indicators (Option<f64>)
    if let Some(rsi) = indicators.rsi_14 {
        println!("RSI(14): {:.2}", rsi);
        if rsi < 30.0 {
            println!("  Oversold");
        } else if rsi > 70.0 {
            println!("  Overbought");
        }
    }

    // Moving averages
    if let Some(sma200) = indicators.sma_200 {
        println!("SMA(200): {:.2}", sma200);
    }

    // MACD (compound - MacdData struct)
    if let Some(macd) = indicators.macd {
        if let Some(line) = macd.line {
            println!("MACD Line: {:.4}", line);
        }
        if let Some(signal) = macd.signal {
            println!("Signal: {:.4}", signal);
        }
        if let Some(histogram) = macd.histogram {
            println!("Histogram: {:.4}", histogram);
        }
    }

    // Stochastic (StochasticData struct)
    if let Some(stoch) = indicators.stochastic {
        if let Some(k) = stoch.k {
            println!("%K: {:.2}", k);
        }
        if let Some(d) = stoch.d {
            println!("%D: {:.2}", d);
        }
    }

    // Bollinger Bands (BollingerBandsData struct)
    if let Some(bb) = indicators.bollinger_bands {
        if let Some(upper) = bb.upper {
            println!("Upper: {:.2}", upper);
        }
        if let Some(middle) = bb.middle {
            println!("Middle: {:.2}", middle);
        }
        if let Some(lower) = bb.lower {
            println!("Lower: {:.2}", lower);
        }
    }

    // Aroon (AroonData struct)
    if let Some(aroon) = indicators.aroon {
        if let Some(up) = aroon.up {
            println!("Aroon Up: {:.2}", up);
        }
        if let Some(down) = aroon.down {
            println!("Aroon Down: {:.2}", down);
        }
    }

    // Ichimoku (IchimokuData struct)
    if let Some(ichimoku) = indicators.ichimoku {
        if let Some(conversion) = ichimoku.conversion_line {
            println!("Conversion Line: {:.2}", conversion);
        }
        if let Some(base) = ichimoku.base_line {
            println!("Base Line: {:.2}", base);
        }
    }
    Ok(())
}
```

## Converting to DataFrame

Convert all indicators to a Polars DataFrame for analysis (requires the `dataframe` feature alongside `indicators`):

```rust no_run feature=dataframe
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let indicators = ticker.indicators(
        Interval::OneDay,
        TimeRange::ThreeMonths
    ).await?;

    let df = indicators.to_dataframe()?;
    println!("{}", df);
    Ok(())
}
```

## Caching behavior

Indicators are cached by (interval, range) combination:

```rust no_run feature=indicators
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;

    // First call fetches and caches
    let ind1 = ticker.indicators(Interval::OneDay, TimeRange::OneMonth).await?;

    // Second call returns cached result
    let ind2 = ticker.indicators(Interval::OneDay, TimeRange::OneMonth).await?;

    // Different range: fetches new data
    let ind3 = ticker.indicators(Interval::OneDay, TimeRange::ThreeMonths).await?;
    Ok(())
}
```

## Common patterns

### Trend confirmation with multiple MAs

```rust no_run feature=indicators
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let indicators = ticker.indicators(Interval::OneDay, TimeRange::OneYear).await?;

    let sma_200 = indicators.sma_200.unwrap_or(0.0);
    let ema_50 = indicators.ema_50.unwrap_or(0.0);
    let ema_20 = indicators.ema_20.unwrap_or(0.0);

    if ema_20 > ema_50 && ema_50 > sma_200 {
        println!("Uptrend confirmed");
    }
    Ok(())
}
```

### RSI extremes

```rust no_run feature=indicators
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let indicators = ticker.indicators(Interval::OneDay, TimeRange::ThreeMonths).await?;

    if let Some(rsi) = indicators.rsi_14 {
        if rsi < 30.0 {
            println!("Oversold");
        } else if rsi > 70.0 {
            println!("Overbought");
        }
    }
    Ok(())
}
```

### MACD crossover

```rust no_run feature=indicators
use finance_query::{Interval, Ticker, TimeRange};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::new("AAPL").await?;
    let indicators = ticker.indicators(Interval::OneDay, TimeRange::ThreeMonths).await?;

    if let Some(macd) = indicators.macd
        && let (Some(line), Some(signal)) = (macd.line, macd.signal)
    {
        if line > signal {
            println!("Bullish MACD crossover");
        } else {
            println!("Bearish MACD crossover");
        }
    }
    Ok(())
}
```

## Best practices

!!! tip "Optimize performance and data usage"
    - Indicators are cached per `(interval, range)`, so a repeated call within the cache TTL neither refetches nor recalculates
    - Store the result in a variable when reading several values, since each call clones the summary
    - Fetch the minimum time range your indicators need to calculate
    - Pattern match on `Option<T>` before using indicator values
    - Indicators need a minimum number of data points to calculate:
        - A 14-period indicator needs at least 14 candles; RSI, MFI, CMO, Aroon and Choppiness need 15, and ADX needs 28
        - MACD needs 34 candles (26 for the slow EMA, then 8 more for the 9-bar signal)
        - Ichimoku computes from 52 candles (the Senkou Span B period), but its leading spans need 78 (52 plus the 26-bar displacement)
        - Short-period indicators (SMA/EMA 10) need at least 10 candles
        - Candlestick patterns need 3+ candles for three-bar patterns
        - With insufficient data, the indicator returns `None`

    ```rust no_run feature=indicators
    use finance_query::{Interval, Ticker, TimeRange};

    #[tokio::main]
    async fn main() -> Result<(), Box<dyn std::error::Error>> {
        // Good: Store result once, access multiple indicators
        let ticker = Ticker::new("AAPL").await?;
        let indicators = ticker.indicators(Interval::OneDay, TimeRange::ThreeMonths).await?;

        if let Some(rsi) = indicators.rsi_14
            && rsi < 30.0
        {
            // Oversold - check other indicators from same result
            if let Some(macd) = &indicators.macd
                && let (Some(line), Some(signal)) = (macd.line, macd.signal)
                && line > signal
            {
                println!("Potential buy: RSI oversold + MACD bullish");
            }
        }

        // Repeated calls hit the cache, but each one clones the whole summary
        let rsi_result = ticker.indicators(Interval::OneDay, TimeRange::ThreeMonths).await?;
        if let Some(rsi) = rsi_result.rsi_14 { /* ... */ }
        let macd_result = ticker.indicators(Interval::OneDay, TimeRange::ThreeMonths).await?;
        Ok(())
    }
    ```

## Next steps

- [Backtesting](backtesting.md) - Use indicators in custom trading strategies
- [Ticker API](ticker.md) - Complete reference for fetching indicators and other data
- [DataFrame Support](dataframe.md) - Convert indicator results to Polars DataFrames for analysis

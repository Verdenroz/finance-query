//! Chart aggregate module
//!
//! Contains the fully typed Chart structure for historical data.

use super::{Candle, ChartMeta};
use crate::Provider;
use crate::constants::{Interval, TimeRange};
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// Fully typed chart data
///
/// Aggregates chart metadata and candles into a single convenient structure.
/// This is the recommended type for serialization and API responses.
/// Used for both single symbol and batch historical data requests.
///
/// Obtain via `Ticker::chart()`, or build one with `init!`.
#[non_exhaustive]
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
pub struct Chart {
    /// Stock symbol
    pub symbol: String,

    /// Chart metadata (exchange, currency, 52-week range, etc.)
    pub meta: ChartMeta,

    /// OHLCV candles/bars
    pub candles: Vec<Candle>,

    /// Time interval used (e.g., `Interval::OneDay`)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interval: Option<Interval>,

    /// Time range used (e.g., `TimeRange::OneYear`)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<TimeRange>,

    /// Which data provider served this data (e.g., "yahoo", "massive").
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub provider_id: Option<Provider>,
}

#[cfg(feature = "dataframe")]
impl Chart {
    /// Converts the candles to a polars DataFrame.
    ///
    /// Each candle becomes a row with columns for symbol, timestamp, open, high, low, close,
    /// volume, adj_close and provider_id. `symbol` repeats the chart's symbol, so frames of
    /// several charts can be stacked and told apart.
    ///
    /// Daily-or-longer charts (`1d`, `5d`, `1wk`, `1mo`, `3mo`) add a `date` column after
    /// `timestamp`: the trading date in the exchange's own time zone
    /// ([`ChartMeta::exchange_timezone_name`], UTC when absent or unrecognised), since a bar that opens at
    /// 09:00 in Tokyo has a UTC `timestamp` on the previous day. Intraday charts have no
    /// `date` column, so the schema depends on the interval.
    ///
    /// `provider_id` is the provider that served each candle (e.g. `"yahoo"`), null when
    /// unknown. It repeats the chart's own [`provider_id`](Self::provider_id), so a join
    /// of two chart frames duplicates the column; drop or rename it before joining.
    pub fn to_dataframe(&self) -> ::polars::prelude::PolarsResult<::polars::prelude::DataFrame> {
        self.frame(self.is_daily_or_longer())
    }

    #[doc(hidden)]
    pub fn is_daily_or_longer(&self) -> bool {
        self.interval
            .is_some_and(|interval| interval.duration_secs() >= 86_400)
    }

    /// The frame with or without the `date` column, so a batch can give every chart one schema.
    #[doc(hidden)]
    pub fn frame(
        &self,
        with_date: bool,
    ) -> ::polars::prelude::PolarsResult<::polars::prelude::DataFrame> {
        use ::polars::prelude::{Int32Chunked, IntoSeries, NewChunkedArray};

        let mut frame = Candle::vec_to_dataframe(&self.candles)?;
        if with_date {
            let zone: Option<chrono_tz::Tz> = self
                .meta
                .exchange_timezone_name
                .as_deref()
                .and_then(|name| name.parse().ok());
            let days = self.candles.iter().map(|candle| {
                let instant = chrono::DateTime::from_timestamp(candle.timestamp, 0)?;
                let date = match zone {
                    Some(zone) => instant.with_timezone(&zone).date_naive(),
                    None => instant.date_naive(),
                };
                Some((date - chrono::NaiveDate::default()).num_days() as i32)
            });
            let date = Int32Chunked::from_iter_options("date".into(), days)
                .into_date()
                .into_series();
            frame.insert_column(1, date.into())?;
        }
        crate::__dataframe::with_leading_column(frame, "symbol", &self.symbol)
    }
}

#[cfg(feature = "indicators")]
impl Chart {
    /// Extracts close prices from candles as a `Vec<f64>`.
    ///
    /// This is a convenience method for passing price data to indicator functions.
    pub fn close_prices(&self) -> Vec<f64> {
        self.candles.iter().map(|c| c.close).collect()
    }

    /// Extracts high prices from candles as a `Vec<f64>`.
    pub fn high_prices(&self) -> Vec<f64> {
        self.candles.iter().map(|c| c.high).collect()
    }

    /// Extracts low prices from candles as a `Vec<f64>`.
    pub fn low_prices(&self) -> Vec<f64> {
        self.candles.iter().map(|c| c.low).collect()
    }

    /// Extracts open prices from candles as a `Vec<f64>`.
    pub fn open_prices(&self) -> Vec<f64> {
        self.candles.iter().map(|c| c.open).collect()
    }

    /// Extracts volumes from candles as a `Vec<f64>`.
    pub fn volumes(&self) -> Vec<f64> {
        self.candles.iter().map(|c| c.volume).collect()
    }

    /// Compute a [`CustomIndicator`](crate::indicators::CustomIndicator) over this
    /// chart's candles.
    ///
    /// The indicator sees no previously computed series, so one that reads
    /// [`IndicatorInput::series`](crate::indicators::IndicatorInput::series)
    /// gets `None` outside a backtest.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use finance_query::indicators::{self, CustomIndicator, IndicatorInput, IndicatorOutput};
    /// use finance_query::{Interval, Ticker, TimeRange};
    ///
    /// struct Range;
    ///
    /// impl CustomIndicator for Range {
    ///     fn key(&self) -> String { "range".into() }
    ///     fn compute(&self, input: &IndicatorInput<'_>) -> indicators::Result<IndicatorOutput> {
    ///         Ok(input.candles().iter().map(|c| Some(c.high - c.low)).collect::<Vec<_>>().into())
    ///     }
    /// }
    ///
    /// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// let ticker = Ticker::new("AAPL").await?;
    /// let chart = ticker.chart(Interval::OneDay, TimeRange::OneMonth).await?;
    ///
    /// let range = chart.custom(&Range)?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn custom(
        &self,
        indicator: &impl crate::indicators::CustomIndicator,
    ) -> crate::indicators::Result<crate::indicators::IndicatorOutput> {
        let no_series = std::collections::HashMap::new();
        indicator.compute(&crate::indicators::IndicatorInput::new(
            &self.candles,
            &no_series,
        ))
    }

    /// Calculate Simple Moving Average (SMA) on close prices.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use finance_query::{Ticker, Interval, TimeRange};
    ///
    /// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// let ticker = Ticker::new("AAPL").await?;
    /// let chart = ticker.chart(Interval::OneDay, TimeRange::OneMonth).await?;
    ///
    /// let sma_20 = chart.sma(20)?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn sma(&self, period: usize) -> crate::indicators::Result<Vec<Option<f64>>> {
        crate::indicators::sma(&self.close_prices(), period)
    }

    /// Calculate Exponential Moving Average (EMA) on close prices.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use finance_query::{Ticker, Interval, TimeRange};
    ///
    /// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// let ticker = Ticker::new("AAPL").await?;
    /// let chart = ticker.chart(Interval::OneDay, TimeRange::OneMonth).await?;
    ///
    /// let ema_12 = chart.ema(12)?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn ema(&self, period: usize) -> crate::indicators::Result<Vec<Option<f64>>> {
        crate::indicators::ema(&self.close_prices(), period)
    }

    /// Calculate Relative Strength Index (RSI) on close prices.
    ///
    /// Returns values between 0 and 100. Readings above 70 indicate overbought,
    /// below 30 indicate oversold conditions.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use finance_query::{Ticker, Interval, TimeRange};
    ///
    /// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// let ticker = Ticker::new("AAPL").await?;
    /// let chart = ticker.chart(Interval::OneDay, TimeRange::OneMonth).await?;
    ///
    /// let rsi = chart.rsi(14)?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn rsi(&self, period: usize) -> crate::indicators::Result<Vec<Option<f64>>> {
        crate::indicators::rsi(&self.close_prices(), period)
    }

    /// Calculate Moving Average Convergence Divergence (MACD).
    ///
    /// Standard parameters are (12, 26, 9).
    ///
    /// # Example
    ///
    /// ```no_run
    /// use finance_query::{Ticker, Interval, TimeRange};
    ///
    /// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// let ticker = Ticker::new("AAPL").await?;
    /// let chart = ticker.chart(Interval::OneDay, TimeRange::OneMonth).await?;
    ///
    /// let macd_result = chart.macd(12, 26, 9)?;
    /// println!("MACD Line: {:?}", macd_result.line);
    /// println!("Signal Line: {:?}", macd_result.signal);
    /// println!("Histogram: {:?}", macd_result.histogram);
    /// # Ok(())
    /// # }
    /// ```
    pub fn macd(
        &self,
        fast_period: usize,
        slow_period: usize,
        signal_period: usize,
    ) -> crate::indicators::Result<crate::indicators::MacdResult> {
        crate::indicators::macd(
            &self.close_prices(),
            fast_period,
            slow_period,
            signal_period,
        )
    }

    /// Calculate Bollinger Bands.
    ///
    /// Standard parameters are (20, 2.0) for period and std_dev_multiplier.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use finance_query::{Ticker, Interval, TimeRange};
    ///
    /// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// let ticker = Ticker::new("AAPL").await?;
    /// let chart = ticker.chart(Interval::OneDay, TimeRange::OneMonth).await?;
    ///
    /// let bb = chart.bollinger_bands(20, 2.0)?;
    /// println!("Upper: {:?}", bb.upper);
    /// println!("Middle: {:?}", bb.middle);
    /// println!("Lower: {:?}", bb.lower);
    /// # Ok(())
    /// # }
    /// ```
    pub fn bollinger_bands(
        &self,
        period: usize,
        std_dev_multiplier: f64,
    ) -> crate::indicators::Result<crate::indicators::BollingerBandsResult> {
        crate::indicators::bollinger_bands(&self.close_prices(), period, std_dev_multiplier)
    }

    /// Calculate Average True Range (ATR).
    ///
    /// ATR measures market volatility. Standard period is 14.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use finance_query::{Ticker, Interval, TimeRange};
    ///
    /// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// let ticker = Ticker::new("AAPL").await?;
    /// let chart = ticker.chart(Interval::OneDay, TimeRange::OneMonth).await?;
    ///
    /// let atr = chart.atr(14)?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn atr(&self, period: usize) -> crate::indicators::Result<Vec<Option<f64>>> {
        crate::indicators::atr(
            &self.high_prices(),
            &self.low_prices(),
            &self.close_prices(),
            period,
        )
    }

    /// Detect candlestick patterns across all bars.
    ///
    /// Returns a `Vec<Option<CandlePattern>>` of the same length as `candles`.
    /// `Some(pattern)` means a pattern was detected on that bar; `None` means
    /// no pattern matched. Three-bar patterns take precedence over two-bar,
    /// which take precedence over one-bar.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use finance_query::{Ticker, Interval, TimeRange};
    /// use finance_query::indicators::{CandlePattern, PatternSentiment};
    ///
    /// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// let ticker = Ticker::new("AAPL").await?;
    /// let chart = ticker.chart(Interval::OneDay, TimeRange::SixMonths).await?;
    ///
    /// let signals = chart.patterns();
    /// let bullish_count = signals
    ///     .iter()
    ///     .filter(|s| s.map(|p| p.sentiment() == PatternSentiment::Bullish).unwrap_or(false))
    ///     .count();
    /// println!("{bullish_count} bullish patterns in the last 6 months");
    /// # Ok(())
    /// # }
    /// ```
    pub fn patterns(&self) -> Vec<Option<crate::indicators::CandlePattern>> {
        crate::indicators::patterns(&self.candles)
    }

    /// Calculate classic (standard) Pivot Points.
    ///
    /// Each bar's levels are derived from the **previous** bar's
    /// high/low/close; the first bar is `None`.
    pub fn pivot_points(
        &self,
    ) -> crate::indicators::Result<Vec<Option<crate::indicators::PivotPoints>>> {
        crate::indicators::pivot_points(
            &self.high_prices(),
            &self.low_prices(),
            &self.close_prices(),
        )
    }

    /// Calculate Fibonacci Pivot Points.
    ///
    /// Same central pivot as [`pivot_points`](Self::pivot_points), but uses
    /// Fibonacci retracement ratios of the previous bar's range for the
    /// support/resistance levels.
    pub fn fibonacci_pivot_points(
        &self,
    ) -> crate::indicators::Result<Vec<Option<crate::indicators::PivotPoints>>> {
        crate::indicators::fibonacci_pivot_points(
            &self.high_prices(),
            &self.low_prices(),
            &self.close_prices(),
        )
    }

    /// Transform candles into Heikin-Ashi ("average bar") candles.
    ///
    /// Smooths price action to make the prevailing trend easier to read.
    /// Volume, timestamp, adjusted close, and provider id pass through
    /// unchanged — only open/high/low/close are recomputed.
    pub fn heikin_ashi(&self) -> crate::indicators::Result<Vec<crate::Candle>> {
        crate::indicators::heikin_ashi(&self.candles)
    }

    /// Calculate ZigZag swing points using a fractional reversal threshold.
    ///
    /// `deviation_rate` is the minimum reversal size (e.g. `0.05` for 5%)
    /// required before a swing high/low is confirmed.
    pub fn zigzag(
        &self,
        deviation_rate: f64,
    ) -> crate::indicators::Result<Vec<crate::indicators::ZigZagPoint>> {
        crate::indicators::zigzag(&self.high_prices(), &self.low_prices(), deviation_rate)
    }

    /// Calculate rolling Fibonacci Retracement levels over a `period`-bar
    /// lookback window.
    pub fn fibonacci_retracement(
        &self,
        period: usize,
    ) -> crate::indicators::Result<Vec<Option<crate::indicators::FibonacciLevels>>> {
        crate::indicators::fibonacci_retracement(&self.high_prices(), &self.low_prices(), period)
    }
}

#[cfg(feature = "risk")]
impl Chart {
    /// Simple close-to-close returns of the candles, one fewer than
    /// `candles`. See [`risk::returns`](crate::risk::returns).
    ///
    /// `close` is not dividend-adjusted, so returns exclude dividends.
    pub fn returns(&self) -> Vec<f64> {
        crate::risk::returns(&self.candles)
    }
}

#[cfg(all(test, feature = "risk"))]
mod tests {
    use super::*;

    #[test]
    fn returns_match_risk_returns() {
        let candles: Vec<Candle> = [100.0, 110.0, 99.0]
            .into_iter()
            .map(|c| Candle::__new(0, c, c, c, c, 1.0, None, None))
            .collect();
        let chart = Chart {
            symbol: "X".into(),
            meta: ChartMeta::default(),
            candles,
            interval: None,
            range: None,
            provider_id: None,
        };
        assert_eq!(chart.returns(), crate::risk::returns(&chart.candles));
        assert_eq!(chart.returns().len(), 2);
    }
}

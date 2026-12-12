//! Canonical series keys of an [`Indicator`].

use super::Indicator;

fn single(output: usize, key: impl FnOnce() -> String) -> Option<String> {
    (output == 0).then(key)
}

fn named(
    id: &str,
    names: &[&str],
    output: usize,
    params: impl FnOnce() -> String,
) -> Option<String> {
    names
        .get(output)
        .map(|name| format!("{id}_{name}_{}", params()))
}

fn pivot_key(prefix: &str, output: usize) -> Option<String> {
    match output {
        0 => Some(prefix.to_string()),
        n => ["r1", "r2", "r3", "s1", "s2", "s3"]
            .get(n - 1)
            .map(|level| format!("{prefix}_{level}")),
    }
}

impl Indicator {
    /// The key of one series this indicator produces, by output index, or
    /// `None` past its last output.
    ///
    /// Builds only that key, where [`keys`](Self::keys) builds them all.
    ///
    /// # Examples
    ///
    /// ```
    /// use finance_query::indicators::Indicator;
    ///
    /// let macd = Indicator::macd(12, 26, 9);
    /// assert_eq!(macd.key(1).as_deref(), Some("macd_signal_12_26_9"));
    /// assert_eq!(macd.key(3), None);
    /// ```
    pub fn key(&self, output: usize) -> Option<String> {
        match *self {
            Self::Sma { period } => single(output, || format!("sma_{period}")),
            Self::Ema { period } => single(output, || format!("ema_{period}")),
            Self::Rsi { period } => single(output, || format!("rsi_{period}")),
            Self::Macd { fast, slow, signal } => {
                named("macd", &["line", "signal", "histogram"], output, || {
                    format!("{fast}_{slow}_{signal}")
                })
            }
            Self::BollingerBands { period, std_dev } => {
                named("bollinger", &["upper", "middle", "lower"], output, || {
                    format!("{period}_{std_dev}")
                })
            }
            Self::Atr { period } => single(output, || format!("atr_{period}")),
            Self::Obv { .. } => single(output, || "obv".to_string()),
            Self::Vwap { .. } => single(output, || "vwap".to_string()),
            Self::Wma { period } => single(output, || format!("wma_{period}")),
            Self::Dema { period } => single(output, || format!("dema_{period}")),
            Self::Tema { period } => single(output, || format!("tema_{period}")),
            Self::Hma { period } => single(output, || format!("hma_{period}")),
            Self::Vwma { period } => single(output, || format!("vwma_{period}")),
            Self::Alma {
                period,
                offset,
                sigma,
            } => single(output, || format!("alma_{period}_{offset}_{sigma}")),
            Self::McginleyDynamic { period } => single(output, || format!("mcginley_{period}")),
            Self::Stochastic {
                k_period,
                k_slow,
                d_period,
            } => named("stochastic", &["k", "d"], output, || {
                format!("{k_period}_{k_slow}_{d_period}")
            }),
            Self::StochasticRsi {
                rsi_period,
                stoch_period,
                k_period,
                d_period,
            } => named("stoch_rsi", &["k", "d"], output, || {
                format!("{rsi_period}_{stoch_period}_{k_period}_{d_period}")
            }),
            Self::Cci { period } => single(output, || format!("cci_{period}")),
            Self::WilliamsR { period } => single(output, || format!("williams_r_{period}")),
            Self::Roc { period } => single(output, || format!("roc_{period}")),
            Self::Momentum { period } => single(output, || format!("momentum_{period}")),
            Self::Cmo { period } => single(output, || format!("cmo_{period}")),
            Self::AwesomeOscillator { fast, slow } => {
                single(output, || format!("ao_{fast}_{slow}"))
            }
            Self::CoppockCurve {
                long_roc,
                short_roc,
                wma_period,
            } => single(output, || {
                format!("coppock_{long_roc}_{short_roc}_{wma_period}")
            }),
            Self::Adx { period } => single(output, || format!("adx_{period}")),
            Self::Aroon { period } => {
                named("aroon", &["up", "down"], output, || format!("{period}"))
            }
            Self::Supertrend { period, multiplier } => {
                named("supertrend", &["value", "is_uptrend"], output, || {
                    format!("{period}_{multiplier}")
                })
            }
            Self::Ichimoku {
                conversion,
                base,
                span_b,
                lagging,
                displacement,
            } => named(
                "ichimoku",
                &["conversion", "base", "leading_a", "leading_b", "lagging"],
                output,
                || format!("{conversion}_{base}_{span_b}_{lagging}_{displacement}"),
            ),
            Self::ParabolicSar { step, max } => single(output, || format!("psar_{step}_{max}")),
            Self::BullBearPower { period } => ["bull_power", "bear_power"]
                .get(output)
                .map(|name| format!("{name}_{period}")),
            Self::ElderRay { period } => ["elder_bull", "elder_bear"]
                .get(output)
                .map(|name| format!("{name}_{period}")),
            Self::KeltnerChannels {
                period,
                atr_period,
                multiplier,
            } => named("keltner", &["upper", "middle", "lower"], output, || {
                format!("{period}_{atr_period}_{multiplier}")
            }),
            Self::DonchianChannels { period } => {
                named("donchian", &["upper", "middle", "lower"], output, || {
                    format!("{period}")
                })
            }
            Self::TrueRange { .. } => single(output, || "true_range".to_string()),
            Self::ChoppinessIndex { period } => single(output, || format!("chop_{period}")),
            Self::Mfi { period } => single(output, || format!("mfi_{period}")),
            Self::Cmf { period } => single(output, || format!("cmf_{period}")),
            Self::ChaikinOscillator { .. } => single(output, || "chaikin_osc".to_string()),
            Self::AccumulationDistribution { .. } => single(output, || "ad".to_string()),
            Self::BalanceOfPower { period } => single(output, || {
                period.map_or_else(|| "bop".to_string(), |p| format!("bop_{p}"))
            }),
            Self::PivotPointsStandard { .. } => pivot_key("pivot", output),
            Self::PivotPointsFibonacci { .. } => pivot_key("fib_pivot", output),
            Self::HeikinAshi { .. } => ["open", "high", "low", "close"]
                .get(output)
                .map(|name| format!("ha_{name}")),
            Self::ZigZag { deviation_rate } => {
                single(output, || format!("zigzag_{deviation_rate}"))
            }
            Self::FibonacciRetracement { period } => [
                "swing_high",
                "swing_low",
                "23_6",
                "38_2",
                "50",
                "61_8",
                "78_6",
            ]
            .get(output)
            .map(|level| format!("fib_{period}_{level}")),
        }
    }

    /// The keys of the series this indicator produces, in output order.
    ///
    /// Every parameter is part of the key, so two parameterizations never
    /// share one. The backtesting engine stores each series under its key.
    ///
    /// # Examples
    ///
    /// ```
    /// use finance_query::indicators::Indicator;
    ///
    /// assert_eq!(Indicator::sma(20).keys(), ["sma_20"]);
    /// assert_eq!(
    ///     Indicator::macd(12, 26, 9).keys(),
    ///     ["macd_line_12_26_9", "macd_signal_12_26_9", "macd_histogram_12_26_9"]
    /// );
    /// ```
    pub fn keys(&self) -> Vec<String> {
        (0..).map_while(|output| self.key(output)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_matches_the_keys_list_and_stops_past_the_last_output() {
        for indicator in [
            Indicator::sma(20),
            Indicator::macd(12, 26, 9),
            Indicator::ichimoku(9, 26, 52, 26, 26),
            Indicator::pivot_points_standard(),
            Indicator::fibonacci_retracement(20),
        ] {
            let keys = indicator.keys();
            for (output, key) in keys.iter().enumerate() {
                assert_eq!(indicator.key(output).as_ref(), Some(key));
            }
            assert_eq!(indicator.key(keys.len()), None);
        }
    }
}

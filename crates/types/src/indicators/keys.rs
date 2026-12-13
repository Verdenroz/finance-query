//! Canonical series keys of an [`Indicator`].

use super::Indicator;

fn single(output: usize, key: impl FnOnce() -> String) -> Option<String> {
    (output == 0).then(key)
}

fn named(
    stem: &str,
    names: &[&str],
    output: usize,
    params: impl FnOnce() -> String,
) -> Option<String> {
    names
        .get(output)
        .map(|name| format!("{stem}_{name}_{}", params()))
}

fn outputs(stem: &str, names: &[&str], output: usize) -> Option<String> {
    names.get(output).map(|name| format!("{stem}_{name}"))
}

const PIVOT_OUTPUTS: [&str; 7] = ["pivot", "r1", "r2", "r3", "s1", "s2", "s3"];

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
            Self::BollingerBands { period, std_dev } => named(
                "bollinger_bands",
                &["upper", "middle", "lower"],
                output,
                || format!("{period}_{std_dev}"),
            ),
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
            Self::McginleyDynamic { period } => {
                single(output, || format!("mcginley_dynamic_{period}"))
            }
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
            } => named("stochastic_rsi", &["k", "d"], output, || {
                format!("{rsi_period}_{stoch_period}_{k_period}_{d_period}")
            }),
            Self::Cci { period } => single(output, || format!("cci_{period}")),
            Self::WilliamsR { period } => single(output, || format!("williams_r_{period}")),
            Self::Roc { period } => single(output, || format!("roc_{period}")),
            Self::Momentum { period } => single(output, || format!("momentum_{period}")),
            Self::Cmo { period } => single(output, || format!("cmo_{period}")),
            Self::AwesomeOscillator { fast, slow } => {
                single(output, || format!("awesome_oscillator_{fast}_{slow}"))
            }
            Self::CoppockCurve {
                long_roc,
                short_roc,
                wma_period,
            } => single(output, || {
                format!("coppock_curve_{long_roc}_{short_roc}_{wma_period}")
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
                &[
                    "conversion_line",
                    "base_line",
                    "leading_span_a",
                    "leading_span_b",
                    "lagging_span",
                ],
                output,
                || format!("{conversion}_{base}_{span_b}_{lagging}_{displacement}"),
            ),
            Self::ParabolicSar { step, max } => {
                single(output, || format!("parabolic_sar_{step}_{max}"))
            }
            Self::ElderRay { period } => {
                named("elder_ray", &["bull_power", "bear_power"], output, || {
                    format!("{period}")
                })
            }
            Self::KeltnerChannels {
                period,
                atr_period,
                multiplier,
            } => named(
                "keltner_channels",
                &["upper", "middle", "lower"],
                output,
                || format!("{period}_{atr_period}_{multiplier}"),
            ),
            Self::DonchianChannels { period } => named(
                "donchian_channels",
                &["upper", "middle", "lower"],
                output,
                || format!("{period}"),
            ),
            Self::TrueRange { .. } => single(output, || "true_range".to_string()),
            Self::ChoppinessIndex { period } => {
                single(output, || format!("choppiness_index_{period}"))
            }
            Self::Mfi { period } => single(output, || format!("mfi_{period}")),
            Self::Cmf { period } => single(output, || format!("cmf_{period}")),
            Self::ChaikinOscillator { .. } => single(output, || "chaikin_oscillator".to_string()),
            Self::AccumulationDistribution { .. } => {
                single(output, || "accumulation_distribution".to_string())
            }
            Self::BalanceOfPower { period } => single(output, || {
                period.map_or_else(
                    || "balance_of_power".to_string(),
                    |p| format!("balance_of_power_{p}"),
                )
            }),
            Self::PivotPointsStandard { .. } => outputs("pivot_points", &PIVOT_OUTPUTS, output),
            Self::PivotPointsFibonacci { .. } => {
                outputs("fibonacci_pivot_points", &PIVOT_OUTPUTS, output)
            }
            Self::HeikinAshi { .. } => {
                outputs("heikin_ashi", &["open", "high", "low", "close"], output)
            }
            Self::ZigZag { deviation_rate } => {
                single(output, || format!("zigzag_{deviation_rate}"))
            }
            Self::FibonacciRetracement { period } => named(
                "fibonacci_retracement",
                &[
                    "swing_high",
                    "swing_low",
                    "level_23_6",
                    "level_38_2",
                    "level_50",
                    "level_61_8",
                    "level_78_6",
                ],
                output,
                || format!("{period}"),
            ),
        }
    }

    /// The keys of the series this indicator produces, in output order.
    ///
    /// Every parameter is part of the key, so two parameterizations never
    /// share one. The backtesting engine stores each series under its key.
    ///
    /// A key starts with the indicator's function name (`parabolic_sar`,
    /// `awesome_oscillator`), the same name its summary field carries.
    /// Single-output keys are `{name}_{params}`. Multi-output keys are
    /// `{name}_{output}_{params}`, with `output` the field name of the
    /// indicator's result type (`bollinger_bands_upper_20_2`). Indicators
    /// without parameters drop the parameter part.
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

    fn stem(indicator: &Indicator) -> &'static str {
        match indicator {
            Indicator::Sma { .. } => "sma",
            Indicator::Ema { .. } => "ema",
            Indicator::Rsi { .. } => "rsi",
            Indicator::Macd { .. } => "macd",
            Indicator::BollingerBands { .. } => "bollinger_bands",
            Indicator::Atr { .. } => "atr",
            Indicator::Obv { .. } => "obv",
            Indicator::Vwap { .. } => "vwap",
            Indicator::Wma { .. } => "wma",
            Indicator::Dema { .. } => "dema",
            Indicator::Tema { .. } => "tema",
            Indicator::Hma { .. } => "hma",
            Indicator::Vwma { .. } => "vwma",
            Indicator::Alma { .. } => "alma",
            Indicator::McginleyDynamic { .. } => "mcginley_dynamic",
            Indicator::Stochastic { .. } => "stochastic",
            Indicator::StochasticRsi { .. } => "stochastic_rsi",
            Indicator::Cci { .. } => "cci",
            Indicator::WilliamsR { .. } => "williams_r",
            Indicator::Roc { .. } => "roc",
            Indicator::Momentum { .. } => "momentum",
            Indicator::Cmo { .. } => "cmo",
            Indicator::AwesomeOscillator { .. } => "awesome_oscillator",
            Indicator::CoppockCurve { .. } => "coppock_curve",
            Indicator::Adx { .. } => "adx",
            Indicator::Aroon { .. } => "aroon",
            Indicator::Supertrend { .. } => "supertrend",
            Indicator::Ichimoku { .. } => "ichimoku",
            Indicator::ParabolicSar { .. } => "parabolic_sar",
            Indicator::ElderRay { .. } => "elder_ray",
            Indicator::KeltnerChannels { .. } => "keltner_channels",
            Indicator::DonchianChannels { .. } => "donchian_channels",
            Indicator::TrueRange { .. } => "true_range",
            Indicator::ChoppinessIndex { .. } => "choppiness_index",
            Indicator::Mfi { .. } => "mfi",
            Indicator::Cmf { .. } => "cmf",
            Indicator::ChaikinOscillator { .. } => "chaikin_oscillator",
            Indicator::AccumulationDistribution { .. } => "accumulation_distribution",
            Indicator::BalanceOfPower { .. } => "balance_of_power",
            Indicator::PivotPointsStandard { .. } => "pivot_points",
            Indicator::PivotPointsFibonacci { .. } => "fibonacci_pivot_points",
            Indicator::HeikinAshi { .. } => "heikin_ashi",
            Indicator::ZigZag { .. } => "zigzag",
            Indicator::FibonacciRetracement { .. } => "fibonacci_retracement",
        }
    }

    #[test]
    fn every_key_starts_with_the_indicator_function_name() {
        let indicators = [
            Indicator::sma(20),
            Indicator::ema(20),
            Indicator::rsi(14),
            Indicator::macd(12, 26, 9),
            Indicator::bollinger_bands(20, 2.0),
            Indicator::atr(14),
            Indicator::obv(),
            Indicator::vwap(),
            Indicator::wma(20),
            Indicator::dema(20),
            Indicator::tema(20),
            Indicator::hma(20),
            Indicator::vwma(20),
            Indicator::alma(9, 0.85, 6.0),
            Indicator::mcginley_dynamic(20),
            Indicator::stochastic(14, 1, 3),
            Indicator::stochastic_rsi(14, 14, 3, 3),
            Indicator::cci(20),
            Indicator::williams_r(14),
            Indicator::roc(12),
            Indicator::momentum(10),
            Indicator::cmo(14),
            Indicator::awesome_oscillator(5, 34),
            Indicator::coppock_curve(14, 11, 10),
            Indicator::adx(14),
            Indicator::aroon(25),
            Indicator::supertrend(10, 3.0),
            Indicator::ichimoku(9, 26, 52, 26, 26),
            Indicator::parabolic_sar(0.02, 0.2),
            Indicator::elder_ray(13),
            Indicator::keltner_channels(20, 10, 2.0),
            Indicator::donchian_channels(20),
            Indicator::true_range(),
            Indicator::choppiness_index(14),
            Indicator::mfi(14),
            Indicator::cmf(20),
            Indicator::chaikin_oscillator(),
            Indicator::accumulation_distribution(),
            Indicator::balance_of_power(Some(14)),
            Indicator::balance_of_power(None),
            Indicator::pivot_points_standard(),
            Indicator::pivot_points_fibonacci(),
            Indicator::heikin_ashi(),
            Indicator::zigzag(0.05),
            Indicator::fibonacci_retracement(20),
        ];
        for indicator in &indicators {
            let stem = stem(indicator);
            for key in indicator.keys() {
                assert!(
                    key == stem || key.starts_with(&format!("{stem}_")),
                    "{key} does not start with {stem}"
                );
            }
        }
    }
}

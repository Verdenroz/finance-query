//! Canonical series keys of an [`Indicator`].

use super::Indicator;

fn outputs(id: &str, names: &[&str], params: String) -> Vec<String> {
    names
        .iter()
        .map(|name| format!("{id}_{name}_{params}"))
        .collect()
}

fn pivot_keys(prefix: &str) -> Vec<String> {
    let mut keys = vec![prefix.to_string()];
    keys.extend(["r1", "r2", "r3", "s1", "s2", "s3"].map(|level| format!("{prefix}_{level}")));
    keys
}

impl Indicator {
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
        match *self {
            Self::Sma { period } => vec![format!("sma_{period}")],
            Self::Ema { period } => vec![format!("ema_{period}")],
            Self::Rsi { period } => vec![format!("rsi_{period}")],
            Self::Macd { fast, slow, signal } => outputs(
                "macd",
                &["line", "signal", "histogram"],
                format!("{fast}_{slow}_{signal}"),
            ),
            Self::BollingerBands { period, std_dev } => outputs(
                "bollinger",
                &["upper", "middle", "lower"],
                format!("{period}_{std_dev}"),
            ),
            Self::Atr { period } => vec![format!("atr_{period}")],
            Self::Obv { .. } => vec!["obv".to_string()],
            Self::Vwap { .. } => vec!["vwap".to_string()],
            Self::Wma { period } => vec![format!("wma_{period}")],
            Self::Dema { period } => vec![format!("dema_{period}")],
            Self::Tema { period } => vec![format!("tema_{period}")],
            Self::Hma { period } => vec![format!("hma_{period}")],
            Self::Vwma { period } => vec![format!("vwma_{period}")],
            Self::Alma {
                period,
                offset,
                sigma,
            } => vec![format!("alma_{period}_{offset}_{sigma}")],
            Self::McginleyDynamic { period } => vec![format!("mcginley_{period}")],
            Self::Stochastic {
                k_period,
                k_slow,
                d_period,
            } => outputs(
                "stochastic",
                &["k", "d"],
                format!("{k_period}_{k_slow}_{d_period}"),
            ),
            Self::StochasticRsi {
                rsi_period,
                stoch_period,
                k_period,
                d_period,
            } => outputs(
                "stoch_rsi",
                &["k", "d"],
                format!("{rsi_period}_{stoch_period}_{k_period}_{d_period}"),
            ),
            Self::Cci { period } => vec![format!("cci_{period}")],
            Self::WilliamsR { period } => vec![format!("williams_r_{period}")],
            Self::Roc { period } => vec![format!("roc_{period}")],
            Self::Momentum { period } => vec![format!("momentum_{period}")],
            Self::Cmo { period } => vec![format!("cmo_{period}")],
            Self::AwesomeOscillator { fast, slow } => vec![format!("ao_{fast}_{slow}")],
            Self::CoppockCurve {
                long_roc,
                short_roc,
                wma_period,
            } => vec![format!("coppock_{long_roc}_{short_roc}_{wma_period}")],
            Self::Adx { period } => vec![format!("adx_{period}")],
            Self::Aroon { period } => outputs("aroon", &["up", "down"], format!("{period}")),
            Self::Supertrend { period, multiplier } => outputs(
                "supertrend",
                &["value", "is_uptrend"],
                format!("{period}_{multiplier}"),
            ),
            Self::Ichimoku {
                conversion,
                base,
                span_b,
                lagging,
                displacement,
            } => outputs(
                "ichimoku",
                &["conversion", "base", "leading_a", "leading_b", "lagging"],
                format!("{conversion}_{base}_{span_b}_{lagging}_{displacement}"),
            ),
            Self::ParabolicSar { step, max } => vec![format!("psar_{step}_{max}")],
            Self::BullBearPower { period } => vec![
                format!("bull_power_{period}"),
                format!("bear_power_{period}"),
            ],
            Self::ElderRay { period } => vec![
                format!("elder_bull_{period}"),
                format!("elder_bear_{period}"),
            ],
            Self::KeltnerChannels {
                period,
                atr_period,
                multiplier,
            } => outputs(
                "keltner",
                &["upper", "middle", "lower"],
                format!("{period}_{atr_period}_{multiplier}"),
            ),
            Self::DonchianChannels { period } => outputs(
                "donchian",
                &["upper", "middle", "lower"],
                format!("{period}"),
            ),
            Self::TrueRange { .. } => vec!["true_range".to_string()],
            Self::ChoppinessIndex { period } => vec![format!("chop_{period}")],
            Self::Mfi { period } => vec![format!("mfi_{period}")],
            Self::Cmf { period } => vec![format!("cmf_{period}")],
            Self::ChaikinOscillator { .. } => vec!["chaikin_osc".to_string()],
            Self::AccumulationDistribution { .. } => vec!["ad".to_string()],
            Self::BalanceOfPower { period } => {
                vec![period.map_or_else(|| "bop".to_string(), |p| format!("bop_{p}"))]
            }
            Self::PivotPointsStandard { .. } => pivot_keys("pivot"),
            Self::PivotPointsFibonacci { .. } => pivot_keys("fib_pivot"),
            Self::HeikinAshi { .. } => ["open", "high", "low", "close"]
                .map(|o| format!("ha_{o}"))
                .to_vec(),
            Self::ZigZag { deviation_rate } => vec![format!("zigzag_{deviation_rate}")],
            Self::FibonacciRetracement { period } => [
                "swing_high",
                "swing_low",
                "23_6",
                "38_2",
                "50",
                "61_8",
                "78_6",
            ]
            .map(|o| format!("fib_{period}_{o}"))
            .to_vec(),
        }
    }
}

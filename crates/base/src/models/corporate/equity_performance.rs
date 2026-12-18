//! Equity Performance Module
//!
//! Contains equity performance data comparing stock returns against a benchmark
//! over various time periods.

use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// Equity performance data comparing stock returns to benchmark
#[derive(Default, Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct EquityPerformance {
    /// Maximum age of the data in seconds
    #[serde(default)]
    pub max_age: Option<i64>,

    /// Benchmark information
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(flatten))]
    pub benchmark: Option<Benchmark>,

    /// Stock performance overview across multiple time periods
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(flatten))]
    pub performance_overview: Option<PerformanceOverview>,

    /// Benchmark performance overview for comparison
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(flatten))]
    pub performance_overview_benchmark: Option<PerformanceOverview>,
}

/// Benchmark information
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct Benchmark {
    /// Benchmark symbol (e.g., "^GSPC" for S&P 500)
    #[serde(default)]
    pub symbol: Option<String>,

    /// Benchmark short name (e.g., "S&P 500")
    #[serde(default)]
    pub short_name: Option<String>,
}

/// Performance metrics across multiple time periods
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct PerformanceOverview {
    /// Date the performance data is as of (Unix timestamp)
    #[serde(default)]
    #[cfg_attr(feature = "dataframe", dataframe(date = "s"))]
    pub as_of_date: Option<crate::models::quote::FormattedValue<i64>>,

    /// 5-day return as a fraction
    #[serde(default)]
    pub five_days_return: Option<crate::models::quote::FormattedValue<f64>>,

    /// 1-month return as a fraction
    #[serde(default)]
    pub one_month_return: Option<crate::models::quote::FormattedValue<f64>>,

    /// 3-month return as a fraction
    #[serde(default)]
    pub three_month_return: Option<crate::models::quote::FormattedValue<f64>>,

    /// 6-month return as a fraction
    #[serde(default)]
    pub six_month_return: Option<crate::models::quote::FormattedValue<f64>>,

    /// Year-to-date return, in percent
    #[serde(default, alias = "ytdReturnPct")]
    pub ytd_return_percent: Option<crate::models::quote::FormattedValue<f64>>,

    /// 1-year total return as a fraction
    #[serde(default)]
    pub one_year_total_return: Option<crate::models::quote::FormattedValue<f64>>,

    /// 2-year total return as a fraction
    #[serde(default)]
    pub two_year_total_return: Option<crate::models::quote::FormattedValue<f64>>,

    /// 3-year total return as a fraction
    #[serde(default)]
    pub three_year_total_return: Option<crate::models::quote::FormattedValue<f64>>,

    /// 5-year total return as a fraction
    #[serde(default)]
    pub five_year_total_return: Option<crate::models::quote::FormattedValue<f64>>,

    /// 10-year total return as a fraction
    #[serde(default)]
    pub ten_year_total_return: Option<crate::models::quote::FormattedValue<f64>>,

    /// Maximum return as a fraction (all-time)
    #[serde(default)]
    pub max_return: Option<crate::models::quote::FormattedValue<f64>>,
}

impl PerformanceOverview {
    fn with_percent_units(self) -> Self {
        Self {
            ytd_return_percent: self
                .ytd_return_percent
                .map(crate::models::quote::FormattedValue::fraction_to_percent),
            ..self
        }
    }
}

impl EquityPerformance {
    /// Rescales both overviews' year-to-date percents from Yahoo's fractions to percent.
    #[doc(hidden)]
    pub fn with_percent_units(self) -> Self {
        Self {
            performance_overview: self
                .performance_overview
                .map(PerformanceOverview::with_percent_units),
            performance_overview_benchmark: self
                .performance_overview_benchmark
                .map(PerformanceOverview::with_percent_units),
            ..self
        }
    }

    /// Returns the stock's year-to-date return as a fraction (`0.15` is +15%)
    pub fn ytd_return(&self) -> Option<f64> {
        let points = self
            .performance_overview
            .as_ref()?
            .ytd_return_percent
            .as_ref()?;
        points.raw.map(|v| v / 100.0)
    }

    /// Returns the benchmark's year-to-date return as a fraction
    pub fn benchmark_ytd_return(&self) -> Option<f64> {
        let points = self
            .performance_overview_benchmark
            .as_ref()?
            .ytd_return_percent
            .as_ref()?;
        points.raw.map(|v| v / 100.0)
    }

    /// Returns the stock's outperformance vs benchmark for YTD as a fraction (positive = outperforming)
    pub fn ytd_vs_benchmark(&self) -> Option<f64> {
        let stock_ytd = self.ytd_return()?;
        let benchmark_ytd = self.benchmark_ytd_return()?;
        Some(stock_ytd - benchmark_ytd)
    }

    /// Returns the stock's 1-year total return as a fraction
    pub fn one_year_return(&self) -> Option<f64> {
        self.performance_overview
            .as_ref()?
            .one_year_total_return
            .as_ref()?
            .raw
    }

    /// Returns the benchmark's 1-year total return as a fraction
    pub fn benchmark_one_year_return(&self) -> Option<f64> {
        self.performance_overview_benchmark
            .as_ref()?
            .one_year_total_return
            .as_ref()?
            .raw
    }

    /// Returns the stock's outperformance vs benchmark for 1 year (positive = outperforming)
    pub fn one_year_vs_benchmark(&self) -> Option<f64> {
        let stock_return = self.one_year_return()?;
        let benchmark_return = self.benchmark_one_year_return()?;
        Some(stock_return - benchmark_return)
    }

    /// Returns the stock's 5-year total return as a fraction
    pub fn five_year_return(&self) -> Option<f64> {
        self.performance_overview
            .as_ref()?
            .five_year_total_return
            .as_ref()?
            .raw
    }

    /// Returns the benchmark's 5-year total return as a fraction
    pub fn benchmark_five_year_return(&self) -> Option<f64> {
        self.performance_overview_benchmark
            .as_ref()?
            .five_year_total_return
            .as_ref()?
            .raw
    }

    /// Returns the stock's outperformance vs benchmark for 5 years (positive = outperforming)
    pub fn five_year_vs_benchmark(&self) -> Option<f64> {
        let stock_return = self.five_year_return()?;
        let benchmark_return = self.benchmark_five_year_return()?;
        Some(stock_return - benchmark_return)
    }

    /// Returns the benchmark name
    pub fn benchmark_name(&self) -> Option<&str> {
        self.benchmark.as_ref()?.short_name.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_equity_performance_deserialize() {
        // Test JSON uses FormattedValue format: {"raw": value}
        let json = json!({
            "maxAge": 1,
            "benchmark": {
                "symbol": "^GSPC",
                "shortName": "S&P 500"
            },
            "performanceOverview": {
                "asOfDate": {"raw": 1764892800},
                "fiveDaysReturn": {"raw": 0.030622387},
                "oneMonthReturn": {"raw": -0.06551842},
                "threeMonthReturn": {"raw": 0.092266984},
                "sixMonthReturn": {"raw": 0.30325815},
                "ytdReturnPct": {"raw": 35.870054},
                "oneYearTotalReturn": {"raw": 0.2578236},
                "twoYearTotalReturn": {"raw": 2.919418},
                "threeYearTotalReturn": {"raw": 9.992929},
                "fiveYearTotalReturn": {"raw": 12.491636},
                "tenYearTotalReturn": {"raw": 220.57314},
                "maxReturn": {"raw": 4168.3716}
            },
            "performanceOverviewBenchmark": {
                "asOfDate": {"raw": 1764892800},
                "fiveDaysReturn": {"raw": 0.0031113708},
                "oneMonthReturn": {"raw": 0.010904458},
                "threeMonthReturn": {"raw": 0.060001526},
                "sixMonthReturn": {"raw": 0.15676934},
                "ytdReturnPct": {"raw": 16.811156},
                "oneYearTotalReturn": {"raw": 0.13090958},
                "twoYearTotalReturn": {"raw": 0.504298},
                "threeYearTotalReturn": {"raw": 0.71809816},
                "fiveYearTotalReturn": {"raw": 0.85730654},
                "tenYearTotalReturn": {"raw": 2.2846167},
                "maxReturn": {"raw": 388.03735}
            }
        });

        let equity_performance: EquityPerformance = serde_json::from_value(json).unwrap();
        assert_eq!(equity_performance.max_age, Some(1));
        assert_eq!(equity_performance.benchmark_name(), Some("S&P 500"));
        assert!((equity_performance.ytd_return().unwrap() - 0.35870054).abs() < 1e-9);
        assert!((equity_performance.benchmark_ytd_return().unwrap() - 0.16811156).abs() < 1e-9);
    }

    #[test]
    fn test_equity_performance_vs_benchmark() {
        use crate::models::quote::FormattedValue;

        let equity_performance = EquityPerformance {
            max_age: Some(1),
            benchmark: Some(Benchmark {
                symbol: Some("^GSPC".to_string()),
                short_name: Some("S&P 500".to_string()),
            }),
            performance_overview: Some(PerformanceOverview {
                as_of_date: Some(FormattedValue::new(1764892800)),
                five_days_return: Some(FormattedValue::new(0.030622387)),
                one_month_return: Some(FormattedValue::new(-0.06551842)),
                three_month_return: Some(FormattedValue::new(0.092266984)),
                six_month_return: Some(FormattedValue::new(0.30325815)),
                ytd_return_percent: Some(FormattedValue::new(35.870054)),
                one_year_total_return: Some(FormattedValue::new(0.2578236)),
                two_year_total_return: Some(FormattedValue::new(2.919418)),
                three_year_total_return: Some(FormattedValue::new(9.992929)),
                five_year_total_return: Some(FormattedValue::new(12.491636)),
                ten_year_total_return: Some(FormattedValue::new(220.57314)),
                max_return: Some(FormattedValue::new(4168.3716)),
            }),
            performance_overview_benchmark: Some(PerformanceOverview {
                as_of_date: Some(FormattedValue::new(1764892800)),
                five_days_return: Some(FormattedValue::new(0.0031113708)),
                one_month_return: Some(FormattedValue::new(0.010904458)),
                three_month_return: Some(FormattedValue::new(0.060001526)),
                six_month_return: Some(FormattedValue::new(0.15676934)),
                ytd_return_percent: Some(FormattedValue::new(16.811156)),
                one_year_total_return: Some(FormattedValue::new(0.13090958)),
                two_year_total_return: Some(FormattedValue::new(0.504298)),
                three_year_total_return: Some(FormattedValue::new(0.71809816)),
                five_year_total_return: Some(FormattedValue::new(0.85730654)),
                ten_year_total_return: Some(FormattedValue::new(2.2846167)),
                max_return: Some(FormattedValue::new(388.03735)),
            }),
        };

        // Check YTD outperformance (35.87% - 16.81% H 19.06%)
        let ytd_vs = equity_performance.ytd_vs_benchmark().unwrap();
        assert!((ytd_vs - 0.19058898).abs() < 0.0001);

        // Check 1-year outperformance (25.78% - 13.09% H 12.69%)
        let one_year_vs = equity_performance.one_year_vs_benchmark().unwrap();
        assert!((one_year_vs - 0.12691402).abs() < 0.0001);

        // Check 5-year outperformance (1249.16% - 85.73% H 1163.43%)
        let five_year_vs = equity_performance.five_year_vs_benchmark().unwrap();
        assert!((five_year_vs - 11.634329).abs() < 0.001);
    }
}

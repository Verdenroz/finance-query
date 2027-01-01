//! Chart endpoints: time series bars as canonical candles.

use chrono::{DateTime, Datelike, TimeZone, Utc};
use chrono_tz::Tz;
use finance_query_base::error::Result;
use finance_query_base::init;
use finance_query_base::models::chart::{Candle, Chart};
use finance_query_base::providers::Operation;
use finance_query_base::support::calendar::new_york_date;
use finance_query_base::support::common::dates::parse_date;
use finance_query_base::support::common::sessions::last_sessions;
use finance_query_base::{Interval, TimeRange};

use super::super::models::*;
use super::series::{
    time_series_daily, time_series_intraday, time_series_monthly_adjusted,
    time_series_weekly_adjusted,
};

/// The Alpha Vantage series that serves one chart interval.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Series {
    Intraday(AvInterval),
    Daily,
    Weekly,
    Monthly,
}

impl Series {
    fn for_interval(interval: Interval) -> Option<Self> {
        Some(match interval {
            Interval::OneMinute => Self::Intraday(AvInterval::OneMin),
            Interval::FiveMinutes => Self::Intraday(AvInterval::FiveMin),
            Interval::FifteenMinutes => Self::Intraday(AvInterval::FifteenMin),
            Interval::ThirtyMinutes => Self::Intraday(AvInterval::ThirtyMin),
            Interval::OneHour => Self::Intraday(AvInterval::SixtyMin),
            Interval::OneDay => Self::Daily,
            Interval::OneWeek => Self::Weekly,
            Interval::OneMonth => Self::Monthly,
            _ => return None,
        })
    }

    /// Whether the default compact output (the latest 100 bars) spans `secs`.
    /// Weekly and monthly series have no compact form.
    fn compact_spans(self, secs: i64) -> bool {
        let bar_secs = match self {
            Self::Intraday(AvInterval::OneMin) => 60,
            Self::Intraday(AvInterval::FiveMin) => 300,
            Self::Intraday(AvInterval::FifteenMin) => 900,
            Self::Intraday(AvInterval::ThirtyMin) => 1_800,
            Self::Intraday(AvInterval::SixtyMin) => 3_600,
            Self::Daily => 86_400,
            Self::Weekly | Self::Monthly => return true,
        };
        secs <= 100 * bar_secs
    }
}

/// How far back the intraday series reaches when no `month` is requested.
const TRAILING_INTRADAY_SECS: i64 = 30 * 86_400;

async fn fetch_candles(
    symbol: &str,
    series: Series,
    full: bool,
    month: Option<&str>,
) -> Result<Vec<Candle>> {
    let output_size = full.then_some(OutputSize::Full);
    Ok(match series {
        Series::Intraday(interval) => {
            let ts = time_series_intraday(symbol, interval, output_size, month).await?;
            entries_to_candles(ts.entries, series_zone(ts.time_zone.as_deref()))
        }
        Series::Daily => {
            let ts = time_series_daily(symbol, output_size).await?;
            entries_to_candles(ts.entries, series_zone(ts.time_zone.as_deref()))
        }
        Series::Weekly => {
            let ts = time_series_weekly_adjusted(symbol).await?;
            adjusted_entries_to_candles(ts.entries, series_zone(ts.time_zone.as_deref()))
        }
        Series::Monthly => {
            let ts = time_series_monthly_adjusted(symbol).await?;
            adjusted_entries_to_candles(ts.entries, series_zone(ts.time_zone.as_deref()))
        }
    })
}

/// Earliest timestamp `range` keeps, counted back from the newest bar so a range
/// requested outside trading hours still covers the latest session. Year to date
/// starts on January 1 of the New York date of `now`.
fn range_cutoff(range: TimeRange, newest: i64, now: DateTime<Utc>) -> Option<i64> {
    match range {
        TimeRange::Max => None,
        TimeRange::YearToDate => {
            let zone = chrono_tz::America::New_York;
            new_york_date(now)
                .with_ordinal(1)
                .and_then(|jan1| {
                    zone.from_local_datetime(&jan1.and_time(chrono::NaiveTime::MIN))
                        .earliest()
                })
                .map(|midnight| midnight.timestamp())
        }
        _ => Some(newest - range.approx_duration_secs() + 1),
    }
}

fn trim_to_range(candles: Vec<Candle>, range: TimeRange, now: DateTime<Utc>) -> Vec<Candle> {
    let Some(cutoff) = candles
        .last()
        .and_then(|c| range_cutoff(range, c.timestamp, now))
    else {
        return candles;
    };
    candles
        .into_iter()
        .filter(|c| c.timestamp >= cutoff)
        .collect()
}

fn chart(
    symbol: &str,
    interval: Interval,
    range: Option<TimeRange>,
    candles: Vec<Candle>,
) -> Chart {
    init!(Chart {
        symbol: symbol.to_string(),
        meta: Default::default(),
        candles,
        interval: Some(interval),
        range,
        provider_id: Some(finance_query_base::Provider::AlphaVantage),
    })
}

/// Fetch canonical Chart from a symbol with interval/range.
///
/// `close` is Alpha Vantage's as-traded close at every interval, so a split
/// shows as a price gap to the risk metrics, indicators and backtests that read
/// it. Weekly and monthly bars carry Alpha Vantage's adjusted close in
/// `adj_close`; intraday and daily bars leave it `None`, since
/// `TIME_SERIES_DAILY_ADJUSTED` is premium-only.
pub async fn fetch_chart_response(
    symbol: &str,
    interval: Interval,
    range: TimeRange,
) -> Result<Chart> {
    let series = Series::for_interval(interval).ok_or_else(|| {
        Operation::Chart.not_supported(finance_query_base::Provider::AlphaVantage)
    })?;
    if matches!(series, Series::Intraday(_))
        && range.approx_duration_secs() > TRAILING_INTRADAY_SECS
    {
        return Err(Operation::Chart.not_supported(finance_query_base::Provider::AlphaVantage));
    }
    let full = !series.compact_spans(range.approx_duration_secs());
    let candles = fetch_candles(symbol, series, full, None).await?;
    let candles = match (series, range) {
        (Series::Intraday(_) | Series::Daily, TimeRange::OneDay) => last_sessions(candles, 1),
        (Series::Intraday(_) | Series::Daily, TimeRange::FiveDays) => last_sessions(candles, 5),
        _ => trim_to_range(candles, range, Utc::now()),
    };
    Ok(chart(symbol, interval, Some(range), candles))
}

/// Fetch canonical Chart from a symbol with explicit date range.
///
/// Bars are adjusted as in [`fetch_chart_response`].
pub async fn fetch_chart_range_response(
    symbol: &str,
    interval: Interval,
    start: i64,
    end: i64,
) -> Result<Chart> {
    let series = Series::for_interval(interval).ok_or_else(|| {
        Operation::ChartRange.not_supported(finance_query_base::Provider::AlphaVantage)
    })?;
    let start = match series {
        Series::Intraday(_) => start,
        _ => new_york_midnight(start),
    };
    let now = chrono::Utc::now().timestamp();
    let month = match series {
        Series::Intraday(_) => intraday_month(start, end, now)?,
        _ => None,
    };
    let full = month.is_some() || !series.compact_spans(now - start);
    let candles = fetch_candles(symbol, series, full, month.as_deref()).await?;
    if candles.first().is_some_and(|oldest| end < oldest.timestamp) {
        return Err(Operation::ChartRange.not_supported(finance_query_base::Provider::AlphaVantage));
    }
    let candles = candles
        .into_iter()
        .filter(|c| (start..=end).contains(&c.timestamp))
        .collect();
    Ok(chart(symbol, interval, None, candles))
}

/// Midnight in New York of the UTC date holding `seconds`, the stamp of that
/// date's daily bar. Callers encode a date-only start as UTC midnight.
fn new_york_midnight(seconds: i64) -> i64 {
    chrono::DateTime::from_timestamp(seconds, 0)
        .and_then(|utc| {
            chrono_tz::America::New_York
                .from_local_datetime(&utc.date_naive().and_time(chrono::NaiveTime::MIN))
                .earliest()
        })
        .map_or(seconds, |midnight| midnight.timestamp())
}

/// The `month` an intraday window needs: none inside the trailing series, else
/// the one US/Eastern month holding the whole window.
fn intraday_month(start: i64, end: i64, now: i64) -> Result<Option<String>> {
    if now - start <= TRAILING_INTRADAY_SECS {
        return Ok(None);
    }
    let month_of = |t: i64| {
        chrono::DateTime::from_timestamp(t, 0).map(|utc| {
            utc.with_timezone(&chrono_tz::America::New_York)
                .format("%Y-%m")
                .to_string()
        })
    };
    match (month_of(start), month_of(end)) {
        (Some(first), Some(last)) if first == last => Ok(Some(first)),
        _ => Err(Operation::ChartRange.not_supported(finance_query_base::Provider::AlphaVantage)),
    }
}

fn adjusted_entries_to_candles(entries: Vec<AdjustedTimeSeriesEntryDTO>, zone: Tz) -> Vec<Candle> {
    let mut candles: Vec<Candle> = entries
        .into_iter()
        .filter_map(|bar| {
            Some(Candle::__new(
                parse_entry_timestamp(&bar.timestamp, zone)?,
                bar.open,
                bar.high,
                bar.low,
                bar.close,
                bar.volume,
                Some(bar.adjusted_close),
                Some(finance_query_base::Provider::AlphaVantage),
            ))
        })
        .collect();
    candles.sort_unstable_by_key(|c| c.timestamp);
    candles
}

/// Convert time series entries into canonical candles, ascending by timestamp.
///
/// The DTO layer sorts entries newest-first, but `BacktestEngine::run` rejects
/// candles that are not ascending, so the chart bridge normalises here.
fn entries_to_candles(entries: Vec<TimeSeriesEntryDTO>, zone: Tz) -> Vec<Candle> {
    let mut candles: Vec<Candle> = entries
        .into_iter()
        .filter_map(|bar| {
            Some(Candle::__new(
                parse_entry_timestamp(&bar.timestamp, zone)?,
                bar.open,
                bar.high,
                bar.low,
                bar.close,
                bar.volume,
                None,
                Some(finance_query_base::Provider::AlphaVantage),
            ))
        })
        .collect();
    candles.sort_unstable_by_key(|c| c.timestamp);
    candles
}

/// The zone a series' timestamps are written in; Alpha Vantage equity series are US/Eastern.
fn series_zone(time_zone: Option<&str>) -> Tz {
    time_zone
        .and_then(|z| z.parse().ok())
        .unwrap_or(chrono_tz::America::New_York)
}

/// Parse an Alpha Vantage time series key into a Unix timestamp.
///
/// Intraday keys carry a wall-clock time in `zone`; daily, weekly and monthly
/// series are keyed `YYYY-MM-DD` and map to midnight in `zone`.
fn parse_entry_timestamp(key: &str, zone: Tz) -> Option<i64> {
    let local = chrono::NaiveDateTime::parse_from_str(key, "%Y-%m-%d %H:%M:%S")
        .ok()
        .or_else(|| parse_date(key).map(|date| date.and_time(chrono::NaiveTime::MIN)))?;
    zone.from_local_datetime(&local)
        .earliest()
        .map(|t| t.timestamp())
}

#[cfg(test)]
mod tests {
    use super::super::series::{extract_time_zone, parse_time_series};
    use super::*;
    use finance_query_base::error::FinanceError;

    #[tokio::test]
    async fn an_unknown_symbol_is_symbol_not_found_at_every_series() {
        for (interval, range) in [
            (Interval::OneHour, TimeRange::OneDay),
            (Interval::OneDay, TimeRange::OneMonth),
            (Interval::OneWeek, TimeRange::OneYear),
            (Interval::OneMonth, TimeRange::Max),
        ] {
            let (server, _mock) = crate::adapters::alphavantage::invalid_api_call_server().await;
            let err = crate::adapters::alphavantage::with_mock_server(
                &server.url(),
                fetch_chart_response("NOPE", interval, range),
            )
            .await
            .unwrap_err();
            assert!(
                matches!(&err, FinanceError::SymbolNotFound { symbol: Some(s), .. } if s == "NOPE"),
                "{interval:?}: {err:?}"
            );
        }
    }

    fn entry(timestamp: &str, close: f64) -> TimeSeriesEntryDTO {
        TimeSeriesEntryDTO {
            timestamp: timestamp.to_string(),
            open: close,
            high: close,
            low: close,
            close,
            volume: 1.0,
        }
    }

    #[test]
    fn entries_to_candles_sorts_newest_first_entries_ascending() {
        let candles = entries_to_candles(
            vec![
                entry("2024-01-04", 3.0),
                entry("2024-01-03", 2.0),
                entry("2024-01-02", 1.0),
            ],
            chrono_tz::America::New_York,
        );
        assert!(
            candles.windows(2).all(|w| w[0].timestamp <= w[1].timestamp),
            "candles must be ascending"
        );
        assert_eq!(candles[0].close, 1.0);
        assert_eq!(candles[2].close, 3.0);
    }

    #[test]
    fn daily_keys_are_stamped_at_new_york_midnight() {
        let candles =
            entries_to_candles(vec![entry("2024-01-05", 1.0)], chrono_tz::America::New_York);
        assert_eq!(candles[0].timestamp, 1_704_430_800);
    }

    #[test]
    fn intraday_keys_are_eastern_wall_clock_in_winter_and_summer() {
        let zone = series_zone(Some("US/Eastern"));
        let candles = entries_to_candles(
            vec![
                entry("2026-07-14 09:35:00", 2.0),
                entry("2026-01-02 09:30:00", 1.0),
            ],
            zone,
        );
        // 2026-01-02T14:30:00Z (EST, UTC-5) and 2026-07-14T13:35:00Z (EDT, UTC-4).
        assert_eq!(candles[0].timestamp, 1_767_364_200);
        assert_eq!(candles[1].timestamp, 1_784_036_100);
    }

    #[test]
    fn a_series_without_a_time_zone_is_read_as_new_york() {
        assert_eq!(series_zone(None), chrono_tz::America::New_York);
    }

    #[test]
    fn unparseable_keys_drop_the_bar() {
        let zone = chrono_tz::America::New_York;
        assert_eq!(parse_entry_timestamp("not-a-date", zone), None);
        assert_eq!(
            parse_entry_timestamp("2024-01-02", zone),
            Some(1_704_171_600)
        );
        assert!(entries_to_candles(vec![entry("not-a-date", 1.0)], zone).is_empty());
    }

    const DAILY_IBM: &str = r#"{
        "Meta Data": {
            "1. Information": "Daily Prices (open, high, low, close) and Volumes",
            "2. Symbol": "IBM",
            "3. Last Refreshed": "2026-12-14",
            "4. Output Size": "Compact",
            "5. Time Zone": "US/Eastern"
        },
        "Time Series (Daily)": {
            "2026-12-14": {"1. open": "275.0000", "2. high": "276.6700", "3. low": "270.0100", "4. close": "270.7500", "5. volume": "4958708"},
            "2026-12-11": {"1. open": "280.3100", "2. high": "282.7350", "3. low": "272.3800", "4. close": "275.3000", "5. volume": "8828517"},
            "2026-11-13": {"1. open": "250.1000", "2. high": "252.0000", "3. low": "248.5000", "4. close": "251.2000", "5. volume": "5120000"},
            "2026-10-01": {"1. open": "240.0000", "2. high": "243.0000", "3. low": "239.1000", "4. close": "242.5000", "5. volume": "4100000"}
        }
    }"#;

    async fn daily_mock(server: &mut mockito::Server, full: bool) -> mockito::Mock {
        let mut query = vec![mockito::Matcher::UrlEncoded(
            "function".into(),
            "TIME_SERIES_DAILY".into(),
        )];
        if full {
            query.push(mockito::Matcher::UrlEncoded(
                "outputsize".into(),
                "full".into(),
            ));
        }
        server
            .mock("GET", "/query")
            .match_query(mockito::Matcher::AllOf(query))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(DAILY_IBM)
            .expect(1)
            .create_async()
            .await
    }

    /// The documented `TIME_SERIES_WEEKLY_ADJUSTED` shape, which has no split
    /// coefficient, with an older week adjusted to a quarter of its close.
    const WEEKLY_ADJUSTED_SPLIT: &str = r#"{
        "Meta Data": {
            "1. Information": "Weekly Adjusted Prices and Volumes",
            "2. Symbol": "IBM",
            "3. Last Refreshed": "2026-12-11",
            "4. Time Zone": "US/Eastern"
        },
        "Weekly Adjusted Time Series": {
            "2026-12-11": {
                "1. open": "101.0000", "2. high": "103.0000", "3. low": "99.0000",
                "4. close": "102.0000", "5. adjusted close": "102.0000",
                "6. volume": "4000000", "7. dividend amount": "0.0000"
            },
            "2026-12-04": {
                "1. open": "396.0000", "2. high": "404.0000", "3. low": "392.0000",
                "4. close": "400.0000", "5. adjusted close": "100.0000",
                "6. volume": "1000000", "7. dividend amount": "0.0000"
            }
        }
    }"#;

    #[tokio::test]
    async fn weekly_bars_keep_the_raw_close_and_carry_the_adjusted_close() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/query")
            .match_query(mockito::Matcher::UrlEncoded(
                "function".into(),
                "TIME_SERIES_WEEKLY_ADJUSTED".into(),
            ))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(WEEKLY_ADJUSTED_SPLIT)
            .create_async()
            .await;

        let chart = crate::adapters::alphavantage::with_mock_server(
            &server.url(),
            fetch_chart_response("IBM", Interval::OneWeek, TimeRange::Max),
        )
        .await
        .unwrap();

        let closes: Vec<(f64, Option<f64>)> = chart
            .candles
            .iter()
            .map(|c| (c.close, c.adj_close))
            .collect();
        assert_eq!(closes, vec![(400.0, Some(100.0)), (102.0, Some(102.0))]);
    }

    #[tokio::test]
    async fn chart_trims_to_the_range_and_reports_interval_and_range() {
        let mut server = mockito::Server::new_async().await;
        let mock = daily_mock(&mut server, false).await;

        let chart = crate::adapters::alphavantage::with_mock_server(
            &server.url(),
            fetch_chart_response("IBM", Interval::OneDay, TimeRange::OneMonth),
        )
        .await
        .unwrap();

        let days: Vec<i64> = chart.candles.iter().map(|c| c.timestamp).collect();
        // 2026-12-11 and 2026-12-14; the November and October bars fall outside one month.
        assert_eq!(days, vec![1_796_965_200, 1_797_224_400]);
        assert_eq!(chart.interval, Some(Interval::OneDay));
        assert_eq!(chart.range, Some(TimeRange::OneMonth));
        mock.assert_async().await;
    }

    #[tokio::test]
    async fn chart_beyond_the_compact_window_requests_full_output() {
        let mut server = mockito::Server::new_async().await;
        let mock = daily_mock(&mut server, true).await;

        let chart = crate::adapters::alphavantage::with_mock_server(
            &server.url(),
            fetch_chart_response("IBM", Interval::OneDay, TimeRange::OneYear),
        )
        .await
        .unwrap();

        assert_eq!(chart.candles.len(), 4);
        mock.assert_async().await;
    }

    #[tokio::test]
    async fn chart_range_filters_by_timestamp_and_keeps_the_interval() {
        let mut server = mockito::Server::new_async().await;
        let mock = daily_mock(&mut server, false).await;

        let chart = crate::adapters::alphavantage::with_mock_server(
            &server.url(),
            fetch_chart_range_response("IBM", Interval::OneDay, 1_794_528_000, 1_796_965_200),
        )
        .await
        .unwrap();

        assert_eq!(chart.candles.len(), 2);
        assert_eq!(chart.interval, Some(Interval::OneDay));
        assert_eq!(chart.range, None);
        mock.assert_async().await;
    }

    #[tokio::test]
    async fn a_daily_range_keeps_the_bar_of_its_start_day() {
        let mut server = mockito::Server::new_async().await;
        let _mock = daily_mock(&mut server, false).await;

        // 2026-12-11T14:30:00Z to 2026-12-14T05:00:00Z.
        let chart = crate::adapters::alphavantage::with_mock_server(
            &server.url(),
            fetch_chart_range_response("IBM", Interval::OneDay, 1_796_999_400, 1_797_224_400),
        )
        .await
        .unwrap();

        let days: Vec<i64> = chart.candles.iter().map(|c| c.timestamp).collect();
        assert_eq!(days, vec![1_796_965_200, 1_797_224_400]);
    }

    #[tokio::test]
    async fn a_utc_midnight_start_excludes_the_session_before_it() {
        let bar = serde_json::json!({"1. open": "1", "2. high": "1",
            "3. low": "1", "4. close": "1", "5. volume": "1"});
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/query")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_body(
                serde_json::json!({"Time Series (Daily)": {"2026-12-10": bar, "2026-12-11": bar}})
                    .to_string(),
            )
            .create_async()
            .await;

        // 2026-12-11T00:00:00Z to 2026-12-11T23:59:59Z.
        let chart = crate::adapters::alphavantage::with_mock_server(
            &server.url(),
            fetch_chart_range_response("IBM", Interval::OneDay, 1_796_947_200, 1_797_033_599),
        )
        .await
        .unwrap();

        let days: Vec<i64> = chart.candles.iter().map(|c| c.timestamp).collect();
        assert_eq!(days, vec![1_796_965_200]);
    }

    #[tokio::test]
    async fn a_five_day_daily_chart_holds_five_sessions() {
        let bars: serde_json::Map<String, serde_json::Value> =
            ["15", "16", "17", "18", "21", "22", "23"]
                .iter()
                .map(|day| {
                    let bar = serde_json::json!({"1. open": "1", "2. high": "1",
                        "3. low": "1", "4. close": "1", "5. volume": "1"});
                    (format!("2026-12-{day}"), bar)
                })
                .collect();
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/query")
            .match_query(mockito::Matcher::UrlEncoded(
                "function".into(),
                "TIME_SERIES_DAILY".into(),
            ))
            .with_status(200)
            .with_body(serde_json::json!({ "Time Series (Daily)": bars }).to_string())
            .create_async()
            .await;

        let chart = crate::adapters::alphavantage::with_mock_server(
            &server.url(),
            fetch_chart_response("IBM", Interval::OneDay, TimeRange::FiveDays),
        )
        .await
        .unwrap();

        assert_eq!(chart.candles.len(), 5);
    }

    fn week_of_bars() -> Vec<Candle> {
        let keys = [
            "2026-12-07 15:00:00",
            "2026-12-08 10:00:00",
            "2026-12-09 10:00:00",
            "2026-12-10 10:00:00",
            "2026-12-11 10:00:00",
            "2026-12-14 09:30:00",
            "2026-12-14 19:55:00",
        ];
        entries_to_candles(
            keys.iter().map(|key| entry(key, 1.0)).collect(),
            chrono_tz::America::New_York,
        )
    }

    fn session_dates(candles: &[Candle]) -> Vec<chrono::NaiveDate> {
        let mut dates: Vec<_> = candles
            .iter()
            .map(|c| {
                chrono::DateTime::from_timestamp(c.timestamp, 0)
                    .unwrap()
                    .with_timezone(&chrono_tz::America::New_York)
                    .date_naive()
            })
            .collect();
        dates.dedup();
        dates
    }

    #[test]
    fn five_days_from_a_monday_keeps_five_sessions() {
        let kept = last_sessions(week_of_bars(), 5);
        let dates = session_dates(&kept);
        assert_eq!(dates.len(), 5);
        assert_eq!(
            dates[0],
            chrono::NaiveDate::from_ymd_opt(2026, 12, 8).unwrap()
        );
    }

    #[test]
    fn one_day_keeps_only_the_newest_session() {
        let kept = last_sessions(week_of_bars(), 1);
        assert_eq!(kept.len(), 2);
        assert_eq!(
            session_dates(&kept),
            vec![chrono::NaiveDate::from_ymd_opt(2026, 12, 14).unwrap()]
        );
    }

    #[test]
    fn an_intraday_window_picks_its_month() {
        // now = 2026-12-14T00:00:00Z.
        let now = 1_797_206_400;
        assert_eq!(intraday_month(now - 5 * 86_400, now, now).unwrap(), None);
        // 2026-06-01T14:00:00Z to 2026-06-30T20:00:00Z.
        assert_eq!(
            intraday_month(1_780_322_400, 1_782_849_600, now).unwrap(),
            Some("2026-06".to_string())
        );
        // 2026-05-29T14:00:00Z to 2026-06-01T20:00:00Z.
        let err = intraday_month(1_780_063_200, 1_780_344_000, now).unwrap_err();
        assert!(matches!(err, FinanceError::NotSupported { .. }), "{err}");
    }

    #[tokio::test]
    async fn a_past_intraday_window_requests_its_month() {
        let mut server = mockito::Server::new_async().await;
        let mock = server
            .mock("GET", "/query")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("function".into(), "TIME_SERIES_INTRADAY".into()),
                mockito::Matcher::UrlEncoded("month".into(), "2026-06".into()),
                mockito::Matcher::UrlEncoded("outputsize".into(), "full".into()),
            ]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                r#"{
                    "Meta Data": {"2. Symbol": "IBM", "6. Time Zone": "US/Eastern"},
                    "Time Series (60min)": {
                        "2026-06-30 15:00:00": {"1. open": "1", "2. high": "1", "3. low": "1", "4. close": "1", "5. volume": "1"},
                        "2026-06-01 10:00:00": {"1. open": "1", "2. high": "1", "3. low": "1", "4. close": "1", "5. volume": "1"}
                    }
                }"#,
            )
            .expect(1)
            .create_async()
            .await;

        let chart = crate::adapters::alphavantage::with_mock_server(
            &server.url(),
            fetch_chart_range_response("IBM", Interval::OneHour, 1_780_322_400, 1_782_849_600),
        )
        .await
        .unwrap();

        assert_eq!(chart.candles.len(), 2);
        mock.assert_async().await;
    }

    #[tokio::test]
    async fn a_window_older_than_the_series_is_not_supported() {
        let mut server = mockito::Server::new_async().await;
        let _mock = daily_mock(&mut server, false).await;

        // 2026-09-01 to 2026-09-15, before the oldest bar on 2026-10-01.
        let err = crate::adapters::alphavantage::with_mock_server(
            &server.url(),
            fetch_chart_range_response("IBM", Interval::OneDay, 1_788_220_800, 1_789_430_400),
        )
        .await
        .unwrap_err();

        assert!(matches!(err, FinanceError::NotSupported { .. }), "{err}");
    }

    #[tokio::test]
    async fn an_intraday_range_beyond_the_trailing_month_is_not_supported() {
        let err = fetch_chart_response("IBM", Interval::FiveMinutes, TimeRange::ThreeMonths)
            .await
            .unwrap_err();
        assert!(matches!(err, FinanceError::NotSupported { .. }), "{err}");
    }

    #[tokio::test]
    async fn an_interval_without_a_series_is_not_supported() {
        for interval in [
            Interval::TwoMinutes,
            Interval::NinetyMinutes,
            Interval::FiveDays,
            Interval::ThreeMonths,
        ] {
            let err = fetch_chart_response("IBM", interval, TimeRange::OneMonth)
                .await
                .unwrap_err();
            assert!(
                matches!(err, FinanceError::NotSupported { .. }),
                "{interval:?}: {err}"
            );
        }
    }

    #[test]
    fn compact_output_spans_100_bars() {
        let five_min = Series::Intraday(AvInterval::FiveMin);
        assert!(five_min.compact_spans(TimeRange::OneDay.approx_duration_secs() / 3));
        assert!(!five_min.compact_spans(TimeRange::OneDay.approx_duration_secs()));
        assert!(Series::Daily.compact_spans(TimeRange::ThreeMonths.approx_duration_secs()));
        assert!(!Series::Daily.compact_spans(TimeRange::SixMonths.approx_duration_secs()));
        assert!(Series::Monthly.compact_spans(TimeRange::Max.approx_duration_secs()));
    }

    fn utc(rfc3339: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(rfc3339).unwrap().to_utc()
    }

    #[test]
    fn year_to_date_starts_on_january_first_in_new_york() {
        // 2026-12-14 00:00 UTC, cut at 2026-01-01 00:00 New York.
        let now = utc("2026-12-14T15:00:00Z");
        assert_eq!(
            range_cutoff(TimeRange::YearToDate, 1_797_206_400, now),
            Some(1_767_243_600)
        );
        assert_eq!(range_cutoff(TimeRange::Max, 1_797_206_400, now), None);
    }

    #[test]
    fn year_to_date_before_the_first_session_of_the_year_is_empty() {
        let candles = entries_to_candles(
            vec![entry("2026-12-30", 1.0), entry("2026-12-31", 1.0)],
            chrono_tz::America::New_York,
        );
        let kept = trim_to_range(candles, TimeRange::YearToDate, utc("2027-01-02T15:00:00Z"));
        assert!(kept.is_empty(), "{kept:?}");
    }

    #[tokio::test]
    async fn intraday_series_reads_the_meta_time_zone() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/")
            .match_query(mockito::Matcher::UrlEncoded(
                "function".into(),
                "TIME_SERIES_INTRADAY".into(),
            ))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                r#"{
                    "Meta Data": {
                        "1. Information": "Intraday (5min) open, high, low, close prices and volume",
                        "2. Symbol": "IBM",
                        "3. Last Refreshed": "2026-12-14 19:55:00",
                        "4. Interval": "5min",
                        "5. Output Size": "Compact",
                        "6. Time Zone": "US/Eastern"
                    },
                    "Time Series (5min)": {
                        "2026-12-14 19:55:00": {
                            "1. open": "271.2500",
                            "2. high": "271.2500",
                            "3. low": "271.2500",
                            "4. close": "271.2500",
                            "5. volume": "6"
                        }
                    }
                }"#,
            )
            .create_async()
            .await;

        let client = crate::adapters::alphavantage::build_test_client(&server.url()).unwrap();
        let json = client
            .get(
                "TIME_SERIES_INTRADAY",
                &[("symbol", "IBM"), ("interval", "5min")],
            )
            .await
            .unwrap();
        let zone = series_zone(extract_time_zone(&json).as_deref());
        let candles = entries_to_candles(parse_time_series(&json, "5min").unwrap(), zone);
        // 19:55 EST is 2026-12-15T00:55:00Z.
        assert_eq!(candles[0].timestamp, 1_797_296_100);
    }
}

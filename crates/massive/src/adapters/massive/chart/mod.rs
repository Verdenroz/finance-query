//! Stock aggregate bar endpoints: OHLCV bars, daily summary, previous close.

use chrono::{DateTime, Datelike, Months, NaiveDate, Utc};
use chrono_tz::America::New_York;
use finance_query_base::Provider;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::init;
use finance_query_base::models::chart::{Candle, Chart, ChartMeta};
use finance_query_base::models::quote::QuoteType;
use finance_query_base::providers::Operation;
use finance_query_base::support::calendar::new_york_date;
use finance_query_base::support::common::encode_path_segment;
use finance_query_base::support::common::sessions::{SESSION_LOOKBACK_DAYS, last_sessions};
use finance_query_base::{Interval, TimeRange};

use super::models::*;
use super::{build_client, encode_ticker};

pub(crate) mod bars;
pub(crate) use bars::fetch_stock_bars_page;

/// Fetch aggregate bars (OHLCV) for a stock ticker over a date range.
///
/// # Arguments
///
/// * `ticker` - Stock ticker symbol (e.g., `"AAPL"`)
/// * `multiplier` - Size of the timespan multiplier (e.g., `1`, `5`, `15`)
/// * `timespan` - Timespan unit (e.g., `Timespan::Day`)
/// * `from` - Start date as `"YYYY-MM-DD"` or millisecond timestamp string
/// * `to` - End date as `"YYYY-MM-DD"` or millisecond timestamp string
/// * `params` - Optional parameters (adjusted, limit)
pub async fn stock_aggregates(
    ticker: &str,
    multiplier: u32,
    timespan: Timespan,
    from: &str,
    to: &str,
    params: Option<AggregateParams>,
) -> Result<AggregateResponseDTO> {
    let client = build_client()?;
    let path = format!(
        "/v2/aggs/ticker/{}/range/{}/{}/{}/{}",
        encode_ticker(ticker),
        multiplier,
        timespan.as_str(),
        encode_path_segment(from),
        encode_path_segment(to)
    );

    let mut query_params: Vec<(&str, String)> = Vec::new();
    if let Some(ref p) = params {
        if let Some(adjusted) = p.adjusted {
            query_params.push(("adjusted", adjusted.to_string()));
        }
        if let Some(limit) = p.limit {
            query_params.push(("limit", limit.to_string()));
        }
    }

    let query_refs: Vec<(&str, &str)> =
        query_params.iter().map(|(k, v)| (*k, v.as_str())).collect();

    client
        .get_as(&path, &query_refs, "aggregates", "aggregate response")
        .await
}

/// Most base aggregates one request can return.
const MAX_AGGREGATE_PARAMS: AggregateParams = AggregateParams {
    adjusted: None,
    limit: Some(50_000),
};

/// Helper: convert interval to (multiplier, timespan).
fn interval_to_massive(interval: Interval) -> Result<(u32, Timespan)> {
    Ok(match interval {
        Interval::OneMinute => (1, Timespan::Minute),
        Interval::TwoMinutes => (2, Timespan::Minute),
        Interval::FiveMinutes => (5, Timespan::Minute),
        Interval::FifteenMinutes => (15, Timespan::Minute),
        Interval::ThirtyMinutes => (30, Timespan::Minute),
        Interval::OneHour => (1, Timespan::Hour),
        Interval::NinetyMinutes => (90, Timespan::Minute),
        Interval::OneDay => (1, Timespan::Day),
        Interval::FiveDays => (5, Timespan::Day),
        Interval::OneWeek => (1, Timespan::Week),
        Interval::OneMonth => (1, Timespan::Month),
        Interval::ThreeMonths => (3, Timespan::Month),
        _ => return Err(Operation::Chart.not_supported(Provider::Massive)),
    })
}

/// First trading day in Massive's stock aggregate history.
const FIRST_AGGREGATE_DATE: NaiveDate = match NaiveDate::from_ymd_opt(2003, 9, 10) {
    Some(date) => date,
    None => panic!("invalid first aggregate date"),
};

/// Today's date on the US exchanges.
pub(crate) fn exchange_today() -> NaiveDate {
    chrono::Utc::now().with_timezone(&New_York).date_naive()
}

/// The `(from, to)` dates spanning `range`, ending on the UTC date, the day
/// crypto and FX bars run on. Year-to-date starts on January 1 of the New York
/// year, and one and five day ranges reach back far enough to be cut to
/// sessions.
fn range_to_dates(range: TimeRange, now: DateTime<Utc>) -> Result<(NaiveDate, NaiveDate)> {
    let today = now.date_naive();
    let months = |n| today.checked_sub_months(Months::new(n));
    let from = match range {
        TimeRange::OneDay | TimeRange::FiveDays => {
            today.checked_sub_signed(chrono::Duration::days(SESSION_LOOKBACK_DAYS))
        }
        TimeRange::OneMonth => months(1),
        TimeRange::ThreeMonths => months(3),
        TimeRange::SixMonths => months(6),
        TimeRange::OneYear => months(12),
        TimeRange::TwoYears => months(24),
        TimeRange::FiveYears => months(60),
        TimeRange::TenYears => months(120),
        TimeRange::YearToDate => NaiveDate::from_ymd_opt(new_york_date(now).year(), 1, 1),
        TimeRange::Max => None,
        _ => return Err(Operation::Chart.not_supported(Provider::Massive)),
    };
    Ok((
        from.map_or(FIRST_AGGREGATE_DATE, |from| from.max(FIRST_AGGREGATE_DATE)),
        today,
    ))
}

/// Convert a Unix timestamp to its UTC date.
fn timestamp_to_date(param: &str, ts: i64) -> Result<NaiveDate> {
    chrono::DateTime::from_timestamp(ts, 0)
        .map(|dt| dt.date_naive())
        .ok_or_else(|| FinanceError::invalid_parameter(param, "timestamp out of range"))
}

/// Build a chart from one aggregates response. A response with a `next_url`
/// stops short of the requested window, so it reports no range.
fn aggs_to_chart(
    symbol: &str,
    interval: Interval,
    range: Option<TimeRange>,
    aggs: AggregateResponseDTO,
) -> Chart {
    let range = range.filter(|_| aggs.next_url.is_none());
    init!(Chart {
        symbol: symbol.to_string(),
        meta: init!(ChartMeta {
            instrument_type: instrument_type(symbol),
            ..Default::default()
        }),
        candles: aggs_to_candles(aggs),
        interval: Some(interval),
        range,
        provider_id: Some(Provider::Massive),
    })
}

/// The instrument type a ticker's market prefix names: `X:` crypto, `C:`
/// currency pairs, `I:` indices. Unprefixed tickers are stocks or options.
fn instrument_type(ticker: &str) -> Option<QuoteType> {
    match ticker.split_once(':')?.0 {
        "X" => Some(QuoteType::Cryptocurrency),
        "C" => Some(QuoteType::Currency),
        "I" => Some(QuoteType::Index),
        _ => None,
    }
}

/// Convert aggregate DTO results into canonical candles.
fn aggs_to_candles(aggs: AggregateResponseDTO) -> Vec<Candle> {
    aggs.results
        .into_iter()
        .flatten()
        .map(|r| {
            Candle::__new(
                r.timestamp / 1_000,
                r.open,
                r.high,
                r.low,
                r.close,
                r.volume,
                None,
                Some(Provider::Massive),
            )
        })
        .collect()
}

/// Convert a grouped-daily (all-tickers-for-one-date) response into
/// per-ticker candles. Bars without a `"T"` ticker field are skipped. That
/// shouldn't happen for a grouped-daily response, but single-ticker
/// range/prev responses (which lack `"T"`) share the same DTO.
fn grouped_daily_to_candles(aggs: AggregateResponseDTO) -> Vec<(String, Candle)> {
    aggs.results
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let ticker = r.ticker.clone()?;
            Some((
                ticker,
                Candle::__new(
                    r.timestamp / 1_000,
                    r.open,
                    r.high,
                    r.low,
                    r.close,
                    r.volume,
                    None,
                    Some(Provider::Massive),
                ),
            ))
        })
        .collect()
}

/// Fetch grouped daily OHLCV bars for every stock ticker on `date`
/// (`YYYY-MM-DD`), as `(symbol, candle)` pairs.
pub async fn fetch_grouped_daily_response(date: &str) -> Result<Vec<(String, Candle)>> {
    let aggs = stock_grouped_daily(date, None).await?;
    Ok(grouped_daily_to_candles(aggs))
}

/// Fetch chart data (canonical) for a stock ticker by interval and time range.
///
/// Reads one response of at most 50,000 base aggregates (minute bars for a
/// minute interval). A window holding more returns its earliest bars and
/// reports no range.
pub async fn fetch_chart_response(
    symbol: &str,
    interval: Interval,
    range: TimeRange,
) -> Result<Chart> {
    chart_at(symbol, interval, range, chrono::Utc::now()).await
}

async fn chart_at(
    symbol: &str,
    interval: Interval,
    range: TimeRange,
    now: DateTime<Utc>,
) -> Result<Chart> {
    let sessions = match range {
        TimeRange::OneDay => Some(1),
        TimeRange::FiveDays => Some(5),
        _ => None,
    };
    let (from, to) = range_to_dates(range, now)?;
    let (mult, timespan) = interval_to_massive(interval)?;
    let aggs = stock_aggregates(
        symbol,
        mult,
        timespan,
        &from.to_string(),
        &to.to_string(),
        Some(MAX_AGGREGATE_PARAMS),
    )
    .await?;
    let mut chart = aggs_to_chart(symbol, interval, Some(range), aggs);
    if let Some(sessions) = sessions {
        chart.candles = match chart.meta.instrument_type {
            Some(QuoteType::Cryptocurrency | QuoteType::Currency) => {
                last_days(chart.candles, sessions, interval, now)
            }
            _ => last_sessions(chart.candles, sessions),
        };
    }
    Ok(chart)
}

/// Bars of the last `days` days for a pair that trades around the clock,
/// counted back from the end of the newest bar (or `now`, if sooner), so a
/// forex range asked for over a weekend still holds the last trading hours.
fn last_days(
    mut candles: Vec<Candle>,
    days: usize,
    interval: Interval,
    now: DateTime<Utc>,
) -> Vec<Candle> {
    let Some(newest) = candles.last().map(|c| c.timestamp) else {
        return candles;
    };
    let end = now.timestamp().min(newest + interval.duration_secs());
    let start = end - chrono::Duration::days(days as i64).num_seconds();
    candles.retain(|c| (start..end).contains(&c.timestamp));
    candles
}

/// Fetch chart data (canonical) for a stock ticker by explicit date range.
///
/// Reads one response of at most 50,000 base aggregates; a window holding
/// more returns its earliest bars.
pub async fn fetch_chart_range_response(
    symbol: &str,
    interval: Interval,
    start: i64,
    end: i64,
) -> Result<Chart> {
    let from = timestamp_to_date("start", start)?.to_string();
    let to = timestamp_to_date("end", end)?.to_string();
    let (mult, timespan) = interval_to_massive(interval)?;
    let aggs = stock_aggregates(
        symbol,
        mult,
        timespan,
        &from,
        &to,
        Some(MAX_AGGREGATE_PARAMS),
    )
    .await?;
    Ok(chart_in_window(symbol, interval, aggs, start, end))
}

/// The chart of `aggs` limited to bars stamped within `[start, end]`: the
/// request is by whole UTC days, so it returns bars outside the window.
fn chart_in_window(
    symbol: &str,
    interval: Interval,
    aggs: AggregateResponseDTO,
    start: i64,
    end: i64,
) -> Chart {
    let mut chart = aggs_to_chart(symbol, interval, None, aggs);
    chart
        .candles
        .retain(|c| (start..=end).contains(&c.timestamp));
    chart
}

/// Fetch grouped daily bars for the entire stock market on a given date.
///
/// * `date` - Date as `"YYYY-MM-DD"`
/// * `adjusted` - Whether results are adjusted for splits (default: true)
pub async fn stock_grouped_daily(
    date: &str,
    adjusted: Option<bool>,
) -> Result<AggregateResponseDTO> {
    let client = build_client()?;
    let path = format!(
        "/v2/aggs/grouped/locale/us/market/stocks/{}",
        encode_path_segment(date)
    );

    let adj_str = adjusted.unwrap_or(true).to_string();
    let params = [("adjusted", adj_str.as_str())];

    client
        .get_as(&path, &params, "grouped_daily", "grouped daily response")
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query_base::support::keys::{self, ScopedKey};

    #[test]
    fn interval_to_massive_supports_yahoo_verified_intraday_granularities() {
        assert_eq!(
            interval_to_massive(Interval::TwoMinutes).unwrap(),
            (2, Timespan::Minute)
        );
        assert_eq!(
            interval_to_massive(Interval::NinetyMinutes).unwrap(),
            (90, Timespan::Minute)
        );
        assert_eq!(
            interval_to_massive(Interval::FiveDays).unwrap(),
            (5, Timespan::Day)
        );
    }

    #[test]
    fn range_to_dates_spans_each_range_in_calendar_terms() {
        let now = "2024-03-31T16:00:00Z".parse().unwrap();
        let today = NaiveDate::from_ymd_opt(2024, 3, 31).unwrap();
        let cases = [
            (TimeRange::OneDay, "2024-03-21"),
            (TimeRange::FiveDays, "2024-03-21"),
            (TimeRange::OneMonth, "2024-02-29"),
            (TimeRange::ThreeMonths, "2023-12-31"),
            (TimeRange::SixMonths, "2023-09-30"),
            (TimeRange::OneYear, "2023-03-31"),
            (TimeRange::TwoYears, "2022-03-31"),
            (TimeRange::FiveYears, "2019-03-31"),
            (TimeRange::TenYears, "2014-03-31"),
            (TimeRange::YearToDate, "2024-01-01"),
            (TimeRange::Max, "2003-09-10"),
        ];
        for (range, from) in cases {
            assert_eq!(
                range_to_dates(range, now).unwrap(),
                (from.parse().unwrap(), today),
                "{range:?}"
            );
        }
    }

    const SESSIONS: [&str; 12] = [
        "2025-05-15",
        "2025-05-16",
        "2025-05-19",
        "2025-05-20",
        "2025-05-21",
        "2025-05-22",
        "2025-05-23",
        "2025-05-27",
        "2025-05-28",
        "2025-05-29",
        "2025-05-30",
        "2025-06-02",
    ];

    /// Open times of the bars returned at `now` by a server holding `bars` and
    /// answering only the requested UTC days.
    async fn bars_at(
        symbol: &str,
        now: &str,
        interval: Interval,
        range: TimeRange,
        bars: &[String],
    ) -> Vec<String> {
        let mut server = mockito::Server::new_async().await;
        let bars: Vec<chrono::DateTime<chrono::Utc>> =
            bars.iter().map(|bar| bar.parse().unwrap()).collect();
        server
            .mock("GET", mockito::Matcher::Regex("^/v2/aggs/ticker/".into()))
            .with_body_from_request(move |request| {
                let path = request.path_and_query().split('?').next().unwrap();
                let mut dates = path.rsplit('/');
                let to: NaiveDate = dates.next().unwrap().parse().unwrap();
                let from: NaiveDate = dates.next().unwrap().parse().unwrap();
                let results: Vec<_> = bars
                    .iter()
                    .filter(|at| (from..=to).contains(&at.date_naive()))
                    .map(|at| {
                        serde_json::json!({"o": 1.0, "h": 1.0, "l": 1.0, "c": 1.0,
                            "v": 1.0, "t": at.timestamp_millis()})
                    })
                    .collect();
                serde_json::json!({"status": "OK", "results": results})
                    .to_string()
                    .into()
            })
            .create_async()
            .await;
        let mut key = ScopedKey::new("test-key".into(), std::time::Duration::from_secs(5));
        key.base_url = Some(server.url());
        let chart = keys::scope(
            std::sync::Arc::new([("massive", key)].into()),
            chart_at(symbol, interval, range, now.parse().unwrap()),
        )
        .await
        .unwrap();
        chart
            .candles
            .iter()
            .map(|c| {
                chrono::DateTime::from_timestamp(c.timestamp, 0)
                    .unwrap()
                    .format("%Y-%m-%dT%H:%MZ")
                    .to_string()
            })
            .collect()
    }

    /// Session dates of the stock bars returned at `now`, out of `SESSIONS` up
    /// to that day.
    async fn sessions_at(now: &str, interval: Interval, range: TimeRange) -> Vec<String> {
        let times: &[&str] = match interval {
            Interval::OneDay => &["04:00"],
            _ => &["13:30", "19:55"],
        };
        let bars: Vec<String> = SESSIONS
            .iter()
            .filter(|day| **day <= &now[..10])
            .flat_map(|day| times.iter().map(move |time| format!("{day}T{time}:00Z")))
            .collect();
        let mut days: Vec<String> = bars_at("AAPL", now, interval, range, &bars)
            .await
            .iter()
            .map(|bar| bar[..10].to_string())
            .collect();
        days.dedup();
        days
    }

    #[tokio::test]
    async fn short_ranges_on_a_sunday_end_on_friday() {
        let sunday = "2025-06-01T16:00:00Z";
        for interval in [Interval::FiveMinutes, Interval::OneDay] {
            assert_eq!(
                sessions_at(sunday, interval, TimeRange::OneDay).await,
                ["2025-05-30"],
                "{interval:?}"
            );
            assert_eq!(
                sessions_at(sunday, interval, TimeRange::FiveDays).await,
                SESSIONS[6..11],
                "{interval:?}"
            );
        }
    }

    #[tokio::test]
    async fn short_ranges_count_sessions_across_a_holiday() {
        let thursday = "2025-05-29T21:00:00Z";
        for interval in [Interval::FiveMinutes, Interval::OneDay] {
            assert_eq!(
                sessions_at(thursday, interval, TimeRange::OneDay).await,
                ["2025-05-29"],
                "{interval:?}"
            );
            assert_eq!(
                sessions_at(thursday, interval, TimeRange::FiveDays).await,
                SESSIONS[5..10],
                "{interval:?}"
            );
        }
    }

    #[tokio::test]
    async fn a_crypto_day_runs_past_utc_midnight() {
        let bars = [
            "2025-05-30T12:00:00Z".to_string(),
            "2025-05-31T12:00:00Z".to_string(),
            "2025-06-01T00:30:00Z".to_string(),
        ];
        // 21:00 on Saturday in New York.
        let now = "2025-06-01T01:00:00Z";
        for symbol in ["X:BTCUSD", "C:EURUSD"] {
            assert_eq!(
                bars_at(symbol, now, Interval::OneHour, TimeRange::OneDay, &bars).await,
                ["2025-05-31T12:00Z", "2025-06-01T00:30Z"],
                "{symbol}"
            );
        }
    }

    fn hourly(from: &str, to: &str) -> Vec<String> {
        let to: chrono::DateTime<chrono::Utc> = to.parse().unwrap();
        std::iter::successors(
            Some(from.parse::<chrono::DateTime<chrono::Utc>>().unwrap()),
            |at| Some(*at + chrono::Duration::hours(1)),
        )
        .take_while(|at| *at <= to)
        .map(|at| at.to_rfc3339())
        .collect()
    }

    #[tokio::test]
    async fn crypto_short_ranges_run_back_from_the_newest_bar() {
        let bars = hourly("2025-05-25T00:00:00Z", "2025-06-01T04:00:00Z");
        let now = "2025-06-01T04:30:00Z";
        let day = bars_at("X:BTCUSD", now, Interval::OneHour, TimeRange::OneDay, &bars).await;
        assert_eq!(day.len(), 24);
        assert_eq!(day[0], "2025-05-31T05:00Z");
        assert_eq!(day[23], "2025-06-01T04:00Z");
        let week = bars_at(
            "X:BTCUSD",
            now,
            Interval::OneHour,
            TimeRange::FiveDays,
            &bars,
        )
        .await;
        assert_eq!(week.len(), 120);
        assert_eq!(week[0], "2025-05-27T05:00Z");
    }

    #[tokio::test]
    async fn a_forex_day_over_the_weekend_is_the_last_trading_hours() {
        let bars = hourly("2025-05-28T00:00:00Z", "2025-05-30T20:00:00Z");
        let sunday = "2025-06-01T16:00:00Z";
        let day = bars_at(
            "C:EURUSD",
            sunday,
            Interval::OneHour,
            TimeRange::OneDay,
            &bars,
        )
        .await;
        assert_eq!(day.len(), 24);
        assert_eq!(day[0], "2025-05-29T21:00Z");
        assert_eq!(day[23], "2025-05-30T20:00Z");
    }

    #[tokio::test]
    async fn a_longer_range_runs_past_utc_midnight() {
        let bars = [
            "2025-05-31T12:00:00Z".to_string(),
            "2025-06-01T00:30:00Z".to_string(),
        ];
        assert_eq!(
            bars_at(
                "X:BTCUSD",
                "2025-06-01T01:00:00Z",
                Interval::OneHour,
                TimeRange::OneMonth,
                &bars
            )
            .await,
            ["2025-05-31T12:00Z", "2025-06-01T00:30Z"]
        );
    }

    #[tokio::test]
    async fn year_to_date_on_new_years_eve_keeps_the_new_york_year_and_the_utc_end() {
        let bars = [
            "2025-12-31T12:00:00Z".to_string(),
            "2026-01-01T12:00:00Z".to_string(),
            "2027-01-01T00:30:00Z".to_string(),
        ];
        assert_eq!(
            bars_at(
                "X:BTCUSD",
                "2027-01-01T01:00:00Z",
                Interval::OneHour,
                TimeRange::YearToDate,
                &bars
            )
            .await,
            ["2026-01-01T12:00Z", "2027-01-01T00:30Z"]
        );
    }

    #[test]
    fn range_to_dates_starts_no_earlier_than_the_first_aggregate() {
        let now = "2010-01-04T16:00:00Z".parse().unwrap();
        assert_eq!(
            range_to_dates(TimeRange::TenYears, now).unwrap().0,
            FIRST_AGGREGATE_DATE
        );
    }

    #[test]
    fn out_of_range_timestamps_are_rejected() {
        assert_eq!(
            timestamp_to_date("start", 1_704_067_200).unwrap(),
            NaiveDate::from_ymd_opt(2024, 1, 1).unwrap()
        );
        assert!(matches!(
            timestamp_to_date("start", i64::MAX),
            Err(FinanceError::InvalidParameter { .. })
        ));
    }

    #[test]
    fn a_range_chart_drops_bars_outside_the_window() {
        let bar = |t: i64| serde_json::json!({ "o": 1.0, "h": 2.0, "l": 0.5, "c": 1.5, "v": 10.0, "t": t * 1000 });
        let aggs = serde_json::from_value::<AggregateResponseDTO>(serde_json::json!({
            "ticker": "AAPL",
            "status": "OK",
            "resultsCount": 4,
            "results": [bar(1_704_205_000), bar(1_704_205_800), bar(1_704_212_400), bar(1_704_213_000)],
        }))
        .unwrap();
        let chart = chart_in_window(
            "AAPL",
            Interval::OneHour,
            aggs,
            1_704_205_800,
            1_704_212_400,
        );
        let stamps: Vec<i64> = chart.candles.iter().map(|c| c.timestamp).collect();
        assert_eq!(stamps, [1_704_205_800, 1_704_212_400]);
    }

    #[test]
    fn a_chart_cut_short_by_the_row_limit_reports_no_range() {
        let body = |next_url: Option<&str>| {
            serde_json::from_value::<AggregateResponseDTO>(serde_json::json!({
                "ticker": "AAPL",
                "status": "OK",
                "resultsCount": 1,
                "results": [{ "o": 1.0, "h": 2.0, "l": 0.5, "c": 1.5, "v": 10.0, "t": 1704067200000_i64 }],
                "next_url": next_url,
            }))
            .unwrap()
        };
        let whole = aggs_to_chart(
            "AAPL",
            Interval::OneMinute,
            Some(TimeRange::OneYear),
            body(None),
        );
        let cut = aggs_to_chart(
            "AAPL",
            Interval::OneMinute,
            Some(TimeRange::OneYear),
            body(Some(
                "https://api.massive.com/v2/aggs/ticker/AAPL/range/1/minute/1704153600000/2024-12-31",
            )),
        );
        assert_eq!(whole.range, Some(TimeRange::OneYear));
        assert_eq!(cut.range, None);
        assert_eq!(cut.interval, Some(Interval::OneMinute));
        assert_eq!(cut.candles.len(), 1);
    }

    #[test]
    fn an_index_aggregate_without_volume_maps_to_zero_volume() {
        // Documented index aggregate shape: no `v`, `vw` or `n`.
        let aggs = serde_json::from_value::<AggregateResponseDTO>(serde_json::json!({
            "ticker": "I:SPX",
            "status": "OK",
            "resultsCount": 1,
            "results": [{ "c": 4783.83, "h": 4793.3, "l": 4780.98, "o": 4782.88, "t": 1704171600000_i64 }],
        }))
        .unwrap();
        let candles = aggs_to_candles(aggs);
        assert_eq!(candles.len(), 1);
        assert_eq!(candles[0].close, 4783.83);
        assert_eq!(candles[0].volume, 0.0);
    }

    #[test]
    fn a_chart_annualises_on_the_calendar_of_its_market_prefix() {
        let bars_per_year = |ticker: &str| {
            let aggs = serde_json::from_value::<AggregateResponseDTO>(serde_json::json!({
                "ticker": ticker,
                "status": "OK",
                "resultsCount": 0,
                "results": [],
            }))
            .unwrap();
            aggs_to_chart(ticker, Interval::OneDay, Some(TimeRange::OneMonth), aggs)
                .meta
                .bars_per_year(Interval::OneDay)
        };

        assert_eq!(bars_per_year("X:BTCUSD"), 365.0);
        assert_eq!(bars_per_year("C:EURUSD"), 260.0);
        assert_eq!(bars_per_year("I:SPX"), 252.0);
        assert_eq!(bars_per_year("AAPL"), 252.0);
    }

    #[tokio::test]
    async fn test_stock_aggregates_mock() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/v2/aggs/ticker/AAPL/range/1/day/2024-01-01/2024-01-31")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("apiKey".into(), "test-key".into()),
            ]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "ticker": "AAPL",
                    "status": "OK",
                    "adjusted": true,
                    "queryCount": 1,
                    "resultsCount": 2,
                    "request_id": "abc123",
                    "results": [
                        { "o": 185.09, "h": 187.01, "l": 184.35, "c": 186.19, "v": 65076600.0, "vw": 185.87, "t": 1704067200000_i64, "n": 823456 },
                        { "o": 186.06, "h": 186.74, "l": 185.19, "c": 185.59, "v": 40434100.0, "vw": 185.92, "t": 1704153600000_i64, "n": 612345 }
                    ]
                })
                .to_string(),
            )
            .create_async()
            .await;

        let client = super::super::build_test_client(&server.url()).unwrap();
        let json = client
            .get_raw(
                "/v2/aggs/ticker/AAPL/range/1/day/2024-01-01/2024-01-31",
                &[],
            )
            .await
            .unwrap();

        let resp: AggregateResponseDTO = serde_json::from_value(json).unwrap();
        assert_eq!(resp.ticker.as_deref(), Some("AAPL"));
        let results = resp.results.clone().unwrap();
        assert_eq!(results.len(), 2);
        assert!((results[0].open - 185.09).abs() < 0.01);
        assert!((results[0].close - 186.19).abs() < 0.01);
        assert_eq!(results[0].timestamp, 1704067200000);

        let candles = aggs_to_candles(resp);
        assert_eq!(candles[0].timestamp, 1704067200);
        assert_eq!(candles[1].timestamp, 1704153600);
    }

    #[tokio::test]
    async fn test_stock_grouped_daily_mock_maps_per_ticker_candles() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/v2/aggs/grouped/locale/us/market/stocks/2024-01-15")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("apiKey".into(), "test-key".into()),
            ]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "status": "OK",
                    "adjusted": true,
                    "queryCount": 2,
                    "resultsCount": 2,
                    "results": [
                        { "T": "AAPL", "o": 185.09, "h": 187.01, "l": 184.35, "c": 186.19, "v": 65076600.0, "t": 1704067200000_i64 },
                        { "T": "MSFT", "o": 380.0, "h": 385.0, "l": 378.0, "c": 383.5, "v": 25000000.0, "t": 1704067200000_i64 }
                    ]
                })
                .to_string(),
            )
            .create_async()
            .await;

        let client = super::super::build_test_client(&server.url()).unwrap();
        let json = client
            .get_raw("/v2/aggs/grouped/locale/us/market/stocks/2024-01-15", &[])
            .await
            .unwrap();

        let resp: AggregateResponseDTO = serde_json::from_value(json).unwrap();
        let candles = grouped_daily_to_candles(resp);
        assert_eq!(candles.len(), 2);
        assert_eq!(candles[0].0, "AAPL");
        assert!((candles[0].1.close - 186.19).abs() < 0.01);
        assert_eq!(candles[1].0, "MSFT");
        assert!((candles[1].1.close - 383.5).abs() < 0.01);
        assert_eq!(candles[0].1.timestamp, 1704067200);
    }

    #[tokio::test]
    async fn test_massive_rate_limit_returns_rate_limited_error() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", mockito::Matcher::Any)
            .with_status(429)
            .with_body("{}")
            .create_async()
            .await;

        let client = super::super::build_test_client(&server.url()).unwrap();
        let result = client.get_raw("/v2/aggs/ticker/AAPL/prev", &[]).await;

        assert!(matches!(
            result,
            Err(finance_query_base::error::FinanceError::RateLimited { .. })
        ));
    }

    #[tokio::test]
    async fn test_massive_401_returns_authentication_failed() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", mockito::Matcher::Any)
            .with_status(401)
            .with_body("{}")
            .create_async()
            .await;

        let client = super::super::build_test_client(&server.url()).unwrap();
        let result = client.get_raw("/v2/aggs/ticker/AAPL/prev", &[]).await;

        assert!(matches!(
            result,
            Err(finance_query_base::error::FinanceError::AuthenticationFailed { .. })
        ));
    }

    #[tokio::test]
    async fn test_massive_body_error_status_returns_provider_error() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", mockito::Matcher::Any)
            .with_status(200)
            .with_body(r#"{"status":"ERROR","error":"bad request"}"#)
            .create_async()
            .await;

        let client = super::super::build_test_client(&server.url()).unwrap();
        let result = client.get_raw("/v2/aggs/ticker/AAPL/prev", &[]).await;

        assert!(matches!(
            result,
            Err(finance_query_base::error::FinanceError::Provider { .. })
        ));
    }

    #[tokio::test]
    async fn test_massive_body_not_found_returns_symbol_not_found() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", mockito::Matcher::Any)
            .with_status(200)
            .with_body(r#"{"status":"NOT_FOUND","message":"ticker not found"}"#)
            .create_async()
            .await;

        let client = super::super::build_test_client(&server.url()).unwrap();
        let result = client.get_raw("/v2/aggs/ticker/XYZ/prev", &[]).await;

        assert!(matches!(
            result,
            Err(finance_query_base::error::FinanceError::SymbolNotFound { .. })
        ));
    }

    #[tokio::test]
    async fn test_massive_500_returns_server_error() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", mockito::Matcher::Any)
            .with_status(500)
            .with_body("{}")
            .create_async()
            .await;

        let client = super::super::build_test_client(&server.url()).unwrap();
        let result = client.get_raw("/v2/aggs/ticker/AAPL/prev", &[]).await;

        assert!(matches!(
            result,
            Err(finance_query_base::error::FinanceError::Server { .. })
        ));
    }
}

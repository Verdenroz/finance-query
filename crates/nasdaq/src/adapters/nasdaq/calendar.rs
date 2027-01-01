//! Nasdaq calendar endpoints: fan-out range iteration for day-at-a-time and month-at-a-time APIs.

use chrono::{Datelike, NaiveDate};

use super::models::{NasdaqDividendRow, NasdaqEarningsRow, NasdaqIpoRow, NasdaqSplitRow};
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::init;
use finance_query_base::models::calendar::market::{
    CalendarDetail, CalendarKind, EarningsTime, MarketCalendarEntry,
};
use finance_query_base::providers::Operation;

/// Earnings/dividends/splits are fetched one day at a time; cap the range so
/// a broad request doesn't fan out into hundreds of HTTP calls.
const MAX_DAYS_PER_RANGE: i64 = 92;

/// IPOs are fetched one month at a time.
const MAX_MONTHS_PER_RANGE: i64 = 13;

pub(crate) async fn fetch_market_calendar_response(
    kind: CalendarKind,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<MarketCalendarEntry>> {
    match kind {
        CalendarKind::Earnings => {
            day_range(from, to, MAX_DAYS_PER_RANGE, |date| async move {
                let rows = super::client()?
                    .earnings_for_date(&date.to_string())
                    .await?;
                Ok(rows.into_iter().map(|r| earnings_entry(date, r)).collect())
            })
            .await
        }
        CalendarKind::Dividend => {
            day_range(from, to, MAX_DAYS_PER_RANGE, |date| async move {
                let rows = super::client()?
                    .dividends_for_date(&date.to_string())
                    .await?;
                Ok(rows.into_iter().map(dividend_entry).collect())
            })
            .await
        }
        CalendarKind::Split => {
            day_range(from, to, MAX_DAYS_PER_RANGE, |date| async move {
                let rows = super::client()?.splits_for_date(&date.to_string()).await?;
                Ok(splits_on(date, rows))
            })
            .await
        }
        CalendarKind::Ipo => ipo_calendar(from, to).await,
        _ => {
            Err(Operation::from_calendar(kind).not_supported(finance_query_base::Provider::Nasdaq))
        }
    }
}

async fn ipo_calendar(start: NaiveDate, end: NaiveDate) -> Result<Vec<MarketCalendarEntry>> {
    ensure_ordered(start, end)?;
    let months = months_between(start, end, MAX_MONTHS_PER_RANGE)?;

    let fetches = months
        .into_iter()
        .map(|month| async move { super::client()?.ipos_for_month(&month).await });

    let entries: Vec<MarketCalendarEntry> =
        keep_successes(futures::future::join_all(fetches).await)?
            .into_iter()
            .map(|(action, row)| ipo_entry(action, row))
            .filter(|entry| entry.date.is_some_and(|d| d >= start && d <= end))
            .collect();
    Ok(entries)
}

async fn day_range<F, Fut>(
    start: NaiveDate,
    end: NaiveDate,
    max_days: i64,
    fetch_day: F,
) -> Result<Vec<MarketCalendarEntry>>
where
    F: Fn(NaiveDate) -> Fut,
    Fut: std::future::Future<Output = Result<Vec<MarketCalendarEntry>>>,
{
    ensure_ordered(start, end)?;
    if (end - start).num_days() + 1 > max_days {
        return Err(FinanceError::invalid_parameter(
            "to",
            format!(
                "Nasdaq calendars are queried one day at a time; a range over {max_days} days is too broad"
            ),
        ));
    }

    let days = start.iter_days().take_while(|d| *d <= end);
    keep_successes(futures::future::join_all(days.map(&fetch_day)).await)
}

/// Flatten per-day or per-month results. A retriable failure fails the call, so
/// a partial calendar is not passed off as complete. Other failed requests are
/// skipped, and their first error is returned only when every request failed.
fn keep_successes<T>(results: Vec<Result<Vec<T>>>) -> Result<Vec<T>> {
    let mut first_error = None;
    let mut any_succeeded = false;
    let mut rows = Vec::new();
    for result in results {
        match result {
            Ok(batch) => {
                any_succeeded = true;
                rows.extend(batch);
            }
            Err(err) if err.is_retriable() => return Err(err),
            Err(err) => {
                tracing::warn!(target: log_target!(), "Nasdaq calendar request failed: {err}");
                first_error.get_or_insert(err);
            }
        }
    }
    match first_error {
        Some(err) if !any_succeeded => Err(err),
        _ => Ok(rows),
    }
}

fn ensure_ordered(start: NaiveDate, end: NaiveDate) -> Result<()> {
    if start > end {
        return Err(FinanceError::invalid_parameter(
            "to",
            "must not be before `from`",
        ));
    }
    Ok(())
}

fn months_between(start: NaiveDate, end: NaiveDate, max_months: i64) -> Result<Vec<String>> {
    let months = (end.year() as i64 - start.year() as i64) * 12
        + (end.month() as i64 - start.month() as i64)
        + 1;
    if months > max_months {
        return Err(FinanceError::invalid_parameter(
            "to",
            format!(
                "Nasdaq's IPO calendar is queried one month at a time; a range over {max_months} months is too broad"
            ),
        ));
    }

    let mut out = Vec::new();
    let mut year = start.year();
    let mut month = start.month();
    for _ in 0..months {
        out.push(format!("{year:04}-{month:02}"));
        month += 1;
        if month > 12 {
            month = 1;
            year += 1;
        }
    }
    Ok(out)
}

fn parse_mdy(s: &str) -> Option<NaiveDate> {
    let mut parts = s.trim().split('/');
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    let year: i32 = parts.next()?.parse().ok()?;
    NaiveDate::from_ymd_opt(year, month, day)
}

/// Parse Nasdaq's `Mon/YYYY` fiscal-quarter label to the last calendar day.
fn parse_month_year_to_last_day(s: &str) -> Option<NaiveDate> {
    let (month_str, year_str) = s.trim().split_once('/')?;
    let year: i32 = year_str.parse().ok()?;
    let month = match month_str.to_ascii_lowercase().as_str() {
        "jan" => 1,
        "feb" => 2,
        "mar" => 3,
        "apr" => 4,
        "may" => 5,
        "jun" => 6,
        "jul" => 7,
        "aug" => 8,
        "sep" => 9,
        "oct" => 10,
        "nov" => 11,
        "dec" => 12,
        _ => return None,
    };
    let first_of_next = if month == 12 {
        NaiveDate::from_ymd_opt(year + 1, 1, 1)?
    } else {
        NaiveDate::from_ymd_opt(year, month + 1, 1)?
    };
    first_of_next.pred_opt()
}

/// Parses amounts such as `$1.42`, `-$0.12`, `($0.12)` and `$1,234,567`; `N/A` is `None`.
fn parse_currency(s: &str) -> Option<f64> {
    let s = s.trim();
    let negative = s.starts_with('-') || (s.starts_with('(') && s.ends_with(')'));
    let cleaned: String = s
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let amount: f64 = cleaned.parse().ok()?;
    Some(if negative { -amount } else { amount })
}

fn parse_ratio(s: &str) -> Option<(f64, f64)> {
    let (num, den) = s.split_once(':')?;
    Some((num.trim().parse().ok()?, den.trim().parse().ok()?))
}

fn earnings_entry(date: NaiveDate, row: NasdaqEarningsRow) -> MarketCalendarEntry {
    let time = match row.time.as_deref() {
        Some("time-pre-market") => Some(EarningsTime::BeforeOpen),
        Some("time-after-hours") => Some(EarningsTime::AfterClose),
        Some("time-not-supplied") | None => None,
        Some(_) => Some(EarningsTime::Unknown),
    };
    let amount = |value: &Option<String>| value.as_deref().and_then(parse_currency);
    MarketCalendarEntry::new(
        row.symbol,
        Some(date),
        init!(CalendarDetail::Earnings {
            eps: amount(&row.eps),
            eps_estimated: amount(&row.eps_forecast),
            fiscal_date_ending: row
                .fiscal_quarter_ending
                .as_deref()
                .and_then(parse_month_year_to_last_day),
            time,
            company: row.name.filter(|name| !name.trim().is_empty()),
            estimate_count: row
                .no_of_ests
                .as_deref()
                .and_then(|n| n.trim().parse().ok()),
            surprise_percent: amount(&row.surprise),
            previous_eps: amount(&row.last_year_eps),
            previous_report_date: row.last_year_rpt_dt.as_deref().and_then(parse_mdy),
            market_cap: amount(&row.market_cap),
            ..CalendarDetail::earnings()
        }),
    )
}

fn dividend_entry(row: NasdaqDividendRow) -> MarketCalendarEntry {
    MarketCalendarEntry::new(
        row.symbol,
        row.ex_date.as_deref().and_then(parse_mdy),
        init!(<CalendarDetail>::Dividend {
            dividend: row.dividend_rate,
            adj_dividend: None,
            record_date: row.record_date.as_deref().and_then(parse_mdy),
            payment_date: row.payment_date.as_deref().and_then(parse_mdy),
            declaration_date: row.announcement_date.as_deref().and_then(parse_mdy),
        }),
    )
}

/// Nasdaq answers a split query with every split from `date` onwards, so a
/// day-by-day walk would repeat each split once per earlier day in the range.
fn splits_on(date: NaiveDate, rows: Vec<NasdaqSplitRow>) -> Vec<MarketCalendarEntry> {
    rows.into_iter()
        .map(split_entry)
        .filter(|entry| entry.date == Some(date))
        .collect()
}

fn split_entry(row: NasdaqSplitRow) -> MarketCalendarEntry {
    let (numerator, denominator) = row
        .ratio
        .as_deref()
        .and_then(parse_ratio)
        .map(|(n, d)| (Some(n), Some(d)))
        .unwrap_or((None, None));
    MarketCalendarEntry::new(
        row.symbol,
        row.execution_date.as_deref().and_then(parse_mdy),
        init!(<CalendarDetail>::Split {
            numerator,
            denominator,
        }),
    )
}

fn ipo_entry(action: &str, row: NasdaqIpoRow) -> MarketCalendarEntry {
    let date = row
        .priced_date
        .as_deref()
        .or(row.expected_price_date.as_deref())
        .or(row.withdraw_date.as_deref())
        .or(row.filed_date.as_deref())
        .and_then(parse_mdy);
    MarketCalendarEntry::new(
        row.proposed_ticker_symbol,
        date,
        init!(<CalendarDetail>::Ipo {
            company: row.company_name,
            exchange: row.proposed_exchange,
            status: action.parse().ok(),
            shares: row.shares_offered.as_deref().and_then(parse_currency),
            price_range: row.proposed_share_price,
            market_cap: None,
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
    }

    #[tokio::test]
    async fn range_where_every_day_fails_is_an_error() {
        let result = day_range(day(1), day(3), MAX_DAYS_PER_RANGE, |_| async {
            Err(FinanceError::provider_error(
                finance_query_base::Provider::Nasdaq,
                "down",
            ))
        })
        .await;
        assert!(matches!(result, Err(FinanceError::Provider { .. })));
    }

    async fn range_with_day_two_failing(
        failure: fn() -> FinanceError,
    ) -> Result<Vec<MarketCalendarEntry>> {
        day_range(day(1), day(3), MAX_DAYS_PER_RANGE, |date| async move {
            if date == day(2) {
                Err(failure())
            } else {
                Ok(vec![MarketCalendarEntry::new(
                    None,
                    Some(date),
                    CalendarDetail::earnings(),
                )])
            }
        })
        .await
    }

    #[tokio::test]
    async fn range_keeps_the_days_that_succeeded() {
        let entries = range_with_day_two_failing(|| {
            FinanceError::provider_error(finance_query_base::Provider::Nasdaq, "bad day")
        })
        .await
        .unwrap();
        assert_eq!(entries.len(), 2);
    }

    #[tokio::test]
    async fn a_retriable_failure_fails_the_whole_range() {
        let result = range_with_day_two_failing(|| FinanceError::rate_limited(None)).await;
        assert!(
            matches!(result, Err(FinanceError::RateLimited { .. })),
            "{result:?}"
        );
    }

    #[test]
    fn mdy_dates_parse_regardless_of_padding() {
        assert_eq!(parse_mdy("8/25/2026"), NaiveDate::from_ymd_opt(2026, 8, 25));
        assert_eq!(parse_mdy("9/08/2026"), NaiveDate::from_ymd_opt(2026, 9, 8));
        assert_eq!(parse_mdy("not-a-date"), None);
    }

    #[test]
    fn fiscal_quarter_labels_map_to_month_end() {
        assert_eq!(
            parse_month_year_to_last_day("Jul/2026"),
            NaiveDate::from_ymd_opt(2026, 7, 31)
        );
        assert_eq!(
            parse_month_year_to_last_day("Feb/2024"),
            NaiveDate::from_ymd_opt(2024, 2, 29),
            "leap year"
        );
        assert_eq!(
            parse_month_year_to_last_day("Dec/2026"),
            NaiveDate::from_ymd_opt(2026, 12, 31),
            "year rollover"
        );
        assert_eq!(parse_month_year_to_last_day("garbage"), None);
    }

    #[test]
    fn currency_strings_strip_symbol_and_commas() {
        assert_eq!(parse_currency("$121,887,293,613"), Some(121_887_293_613.0));
        assert_eq!(parse_currency("$2.72"), Some(2.72));
        assert_eq!(parse_currency(""), None);
    }

    #[test]
    fn ratios_parse_with_or_without_spacing() {
        assert_eq!(parse_ratio("4 : 1"), Some((4.0, 1.0)));
        assert_eq!(parse_ratio("3:1"), Some((3.0, 1.0)));
        assert_eq!(parse_ratio("garbage"), None);
    }

    #[tokio::test]
    async fn a_range_over_the_day_cap_is_rejected() {
        let err = day_range(
            NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
            MAX_DAYS_PER_RANGE,
            |_| async { Ok(Vec::new()) },
        )
        .await
        .unwrap_err();
        assert!(matches!(err, FinanceError::InvalidParameter { .. }));
    }

    #[test]
    fn to_before_from_is_rejected() {
        let err = ensure_ordered(
            NaiveDate::from_ymd_opt(2026, 8, 25).unwrap(),
            NaiveDate::from_ymd_opt(2026, 8, 1).unwrap(),
        )
        .unwrap_err();
        assert!(matches!(err, FinanceError::InvalidParameter { .. }));
    }

    #[test]
    fn months_between_spans_year_boundaries() {
        let start = NaiveDate::from_ymd_opt(2026, 11, 15).unwrap();
        let end = NaiveDate::from_ymd_opt(2027, 1, 10).unwrap();
        let months = months_between(start, end, MAX_MONTHS_PER_RANGE).unwrap();
        assert_eq!(months, vec!["2026-11", "2026-12", "2027-01"]);
    }

    fn earnings_detail(date: &str, row: serde_json::Value) -> CalendarDetail {
        let row: NasdaqEarningsRow = serde_json::from_value(row).unwrap();
        earnings_entry(date.parse().unwrap(), row).detail
    }

    #[test]
    fn a_reported_earnings_row_maps_actuals_and_surprise() {
        let row: NasdaqEarningsRow = serde_json::from_value(serde_json::json!({
            "symbol": "AAPL",
            "name": "Apple Inc.",
            "time": "time-after-hours",
            "fiscalQuarterEnding": "Jun/2026",
            "epsForecast": "$1.50",
            "noOfEsts": "14",
            "eps": "$1.62",
            "surprise": "8",
            "marketCap": "$3,512,034,000,000"
        }))
        .unwrap();
        let entry = earnings_entry(NaiveDate::from_ymd_opt(2026, 7, 30).unwrap(), row);
        assert_eq!(entry.symbol.as_deref(), Some("AAPL"));
        assert_eq!(entry.date, NaiveDate::from_ymd_opt(2026, 7, 30));
        let CalendarDetail::Earnings {
            eps,
            eps_estimated,
            fiscal_date_ending,
            time,
            company,
            estimate_count,
            surprise_percent,
            previous_eps,
            previous_report_date,
            market_cap,
            ..
        } = entry.detail
        else {
            panic!("expected Earnings detail");
        };
        assert_eq!((eps, eps_estimated), (Some(1.62), Some(1.50)));
        assert_eq!(fiscal_date_ending, NaiveDate::from_ymd_opt(2026, 6, 30));
        assert_eq!(time, Some(EarningsTime::AfterClose));
        assert_eq!(company.as_deref(), Some("Apple Inc."));
        assert_eq!(estimate_count, Some(14));
        assert_eq!(surprise_percent, Some(8.0));
        assert_eq!(market_cap, Some(3_512_034_000_000.0));
        assert_eq!((previous_eps, previous_report_date), (None, None));
    }

    #[test]
    fn an_upcoming_earnings_row_maps_last_year_and_missing_values() {
        let CalendarDetail::Earnings {
            eps,
            time,
            surprise_percent,
            previous_eps,
            previous_report_date,
            market_cap,
            ..
        } = earnings_detail(
            "2026-10-14",
            serde_json::json!({
                "symbol": "ASML",
                "name": "ASML Holding N.V.",
                "time": "time-pre-market",
                "fiscalQuarterEnding": "Sep/2026",
                "epsForecast": "$12.47",
                "noOfEsts": "3",
                "lastYearRptDt": "10/15/2025",
                "lastYearEPS": "$6.41",
                "marketCap": "N/A"
            }),
        )
        else {
            panic!("expected Earnings detail");
        };
        assert_eq!(time, Some(EarningsTime::BeforeOpen));
        assert_eq!((eps, surprise_percent), (None, None));
        assert_eq!(previous_eps, Some(6.41));
        assert_eq!(previous_report_date, NaiveDate::from_ymd_opt(2025, 10, 15));
        assert_eq!(market_cap, None);
    }

    #[test]
    fn a_loss_row_parses_negative_amounts() {
        let CalendarDetail::Earnings {
            eps,
            eps_estimated,
            time,
            company,
            estimate_count,
            surprise_percent,
            previous_eps,
            ..
        } = earnings_detail(
            "2026-08-05",
            serde_json::json!({
                "symbol": "LOSS",
                "name": " ",
                "time": "time-not-supplied",
                "fiscalQuarterEnding": "Jun/2026",
                "epsForecast": "($0.12)",
                "noOfEsts": "N/A",
                "eps": "($0.15)",
                "surprise": "-25",
                "lastYearEPS": "-$0.20"
            }),
        )
        else {
            panic!("expected Earnings detail");
        };
        assert_eq!(time, None);
        assert_eq!(
            (eps, eps_estimated),
            (Some(-0.15), Some(-0.12)),
            "parentheses mean negative"
        );
        assert_eq!(surprise_percent, Some(-25.0));
        assert_eq!(previous_eps, Some(-0.20));
        assert_eq!((estimate_count, company), (None, None));
    }

    #[test]
    fn dividend_row_maps_rate_and_dates() {
        let row: NasdaqDividendRow = serde_json::from_value(serde_json::json!({
            "symbol": "CDW",
            "dividend_Ex_Date": "8/25/2026",
            "payment_Date": "9/10/2026",
            "record_Date": "8/25/2026",
            "dividend_Rate": 0.63,
            "announcement_Date": "8/22/2026"
        }))
        .unwrap();
        let entry = dividend_entry(row);
        assert_eq!(entry.symbol.as_deref(), Some("CDW"));
        assert_eq!(entry.date, NaiveDate::from_ymd_opt(2026, 8, 25));
        match entry.detail {
            CalendarDetail::Dividend {
                dividend,
                payment_date,
                declaration_date,
                ..
            } => {
                assert_eq!(dividend, Some(0.63));
                assert_eq!(payment_date, NaiveDate::from_ymd_opt(2026, 9, 10));
                assert_eq!(declaration_date, NaiveDate::from_ymd_opt(2026, 8, 22));
            }
            other => panic!("expected Dividend detail, got {other:?}"),
        }
    }

    #[test]
    fn splits_on_keeps_only_the_requested_day() {
        let rows: Vec<NasdaqSplitRow> = serde_json::from_value(serde_json::json!([
            {"symbol": "LARK", "ratio": "5.000%", "executionDate": "11/20/2026"},
            {"symbol": "CBSH", "ratio": "5.000%", "executionDate": "11/23/2026"}
        ]))
        .unwrap();
        let entries = splits_on(NaiveDate::from_ymd_opt(2026, 11, 20).unwrap(), rows);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].symbol.as_deref(), Some("LARK"));
    }

    #[test]
    fn split_row_parses_ratio() {
        let row: NasdaqSplitRow = serde_json::from_value(serde_json::json!({
            "symbol": "APH",
            "ratio": "2 : 1",
            "executionDate": "9/08/2026"
        }))
        .unwrap();
        let entry = split_entry(row);
        assert_eq!(entry.date, NaiveDate::from_ymd_opt(2026, 9, 8));
        match entry.detail {
            CalendarDetail::Split {
                numerator,
                denominator,
                ..
            } => {
                assert_eq!(numerator, Some(2.0));
                assert_eq!(denominator, Some(1.0));
            }
            other => panic!("expected Split detail, got {other:?}"),
        }
    }

    #[test]
    fn ipo_row_prefers_priced_date_and_labels_the_action() {
        use finance_query_base::models::calendar::market::IpoDealStatus;
        let row: NasdaqIpoRow = serde_json::from_value(serde_json::json!({
            "proposedTickerSymbol": "LYNX",
            "companyName": "Lyntris Inc.",
            "proposedExchange": "NYSE",
            "proposedSharePrice": "17.50",
            "sharesOffered": "17,000,000",
            "pricedDate": "8/19/2026"
        }))
        .unwrap();
        let entry = ipo_entry("priced", row);
        assert_eq!(entry.symbol.as_deref(), Some("LYNX"));
        assert_eq!(entry.date, NaiveDate::from_ymd_opt(2026, 8, 19));
        match entry.detail {
            CalendarDetail::Ipo {
                company,
                status,
                shares,
                price_range,
                ..
            } => {
                assert_eq!(company.as_deref(), Some("Lyntris Inc."));
                assert_eq!(status, Some(IpoDealStatus::Priced));
                assert_eq!(shares, Some(17_000_000.0));
                assert_eq!(price_range.as_deref(), Some("17.50"));
            }
            other => panic!("expected Ipo detail, got {other:?}"),
        }
    }
}

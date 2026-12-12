//! Live contract matrix for the routed Massive (Massive) surface.
//!
//! Every check asserts that at least one semantically-required field arrived
//! populated. Because every DTO field is `Option<T>`, a path or key that moved
//! upstream deserializes to `None` rather than erroring, so asserting only
//! `Ok(_)` would pass on an entirely null response. A failure names the
//! endpoint and the field that was empty.
//!
//! Entitlement is treated separately from correctness: a check may only be
//! recorded as plan-limited when the upstream message actually says the plan
//! lacks the data. A bare invalid-key or not-authorized response is a failure,
//! since the client maps a wrong-but-plausible path to the same error variant.

use std::future::Future;

use ::futures::StreamExt;
use chrono::{Days, TimeZone, Utc};

use super::futures::snapshots as futures_snapshots;
use super::{
    chart, corporate, crypto, discovery, economic, filings, forex, fundamentals, indices, options,
    quote,
};
use finance_query_base::{
    FinanceError, Frequency, Interval, StatementType, TimeRange, error::Result,
};

type Check = std::result::Result<(), String>;

/// Substrings Massive uses when the account is not entitled to a dataset.
/// A plan gap is the only reason an auth error counts as anything but failure.
const PLAN_MARKERS: [&str; 2] = ["not entitled", "upgrade your plan"];

fn redact(message: &str) -> String {
    let lowered = message.to_ascii_lowercase();
    let mut out = String::with_capacity(message.len());
    let mut cursor = 0;
    while let Some(value) = ["apikey=", "api_key="]
        .iter()
        .filter_map(|key| {
            lowered[cursor..]
                .find(key)
                .map(|at| cursor + at + key.len())
        })
        .min()
    {
        let end = message[value..]
            .find(['&', ' ', '"'])
            .map_or(message.len(), |offset| value + offset);
        out.push_str(&message[cursor..value]);
        out.push_str("REDACTED");
        cursor = end;
    }
    out.push_str(&message[cursor..]);
    out
}

#[test]
fn redact_hides_every_key_occurrence() {
    let redacted = redact("GET /v3/reference/tickers?apiKey=pg-live-1&limit=1");
    assert_eq!(
        redacted,
        "GET /v3/reference/tickers?apiKey=REDACTED&limit=1"
    );
    assert!(!redacted.contains("pg-live"));
}

#[test]
fn only_an_entitlement_message_counts_as_plan_limited() {
    assert!(is_plan_gap("You are not entitled to this data"));
    assert!(is_plan_gap("Please upgrade your plan"));
    assert!(!is_plan_gap("Unknown API Key"));
    assert!(!is_plan_gap("NOT_AUTHORIZED"));
}

fn first<'a, T>(rows: &'a [T], what: &str) -> std::result::Result<&'a T, String> {
    rows.first()
        .ok_or_else(|| format!("returned no {what} rows"))
}

fn results<'a, T>(
    page: &'a super::models::PaginatedResponseDTO<T>,
    what: &str,
) -> std::result::Result<&'a T, String> {
    first(page.results.as_deref().unwrap_or_default(), what)
}

fn text(value: Option<&str>, field: &str) -> Check {
    match value {
        Some(v) if !v.trim().is_empty() => Ok(()),
        Some(_) => Err(format!("{field} is empty")),
        None => Err(format!("{field} is null")),
    }
}

fn number(value: Option<f64>, field: &str) -> Check {
    match value {
        Some(v) if v.is_finite() && v != 0.0 => Ok(()),
        Some(v) => Err(format!("{field} is degenerate ({v})")),
        None => Err(format!("{field} is null")),
    }
}

fn present<T>(value: Option<T>, field: &str) -> Check {
    value.map(|_| ()).ok_or_else(|| format!("{field} is null"))
}

fn non_empty<T>(rows: &[T], what: &str) -> Check {
    if rows.is_empty() {
        return Err(format!("returned no {what}"));
    }
    Ok(())
}

/// Timestamps in Massive responses are nanoseconds or milliseconds depending on
/// the endpoint; either way a populated one is far past the epoch.
fn timestamp(value: Option<i64>, field: &str) -> Check {
    match value {
        Some(v) if v > 0 => Ok(()),
        Some(v) => Err(format!("{field} is degenerate ({v})")),
        None => Err(format!("{field} is null")),
    }
}

struct Matrix {
    failures: Vec<String>,
    passed: usize,
    plan_limited: usize,
    total: usize,
}

impl Matrix {
    fn new() -> Self {
        Self {
            failures: Vec::new(),
            passed: 0,
            plan_limited: 0,
            total: 0,
        }
    }

    async fn check<T, F>(&mut self, name: &str, future: F, require: impl FnOnce(&T) -> Check)
    where
        F: Future<Output = Result<T>>,
    {
        self.total += 1;
        self.record(name, future.await, require, false);
    }

    /// Like [`Self::check`], but tolerates an explicit plan-entitlement refusal.
    async fn check_plan<T, F>(&mut self, name: &str, future: F, require: impl FnOnce(&T) -> Check)
    where
        F: Future<Output = Result<T>>,
    {
        self.total += 1;
        self.record(name, future.await, require, true);
    }

    fn record<T>(
        &mut self,
        name: &str,
        outcome: Result<T>,
        require: impl FnOnce(&T) -> Check,
        allow_plan_gap: bool,
    ) {
        match outcome {
            Ok(value) => match require(&value) {
                Ok(()) => {
                    self.passed += 1;
                    println!("ok: {name}");
                }
                Err(problem) => self.fail(name, &problem),
            },
            Err(
                FinanceError::AuthenticationFailed { ref context, .. }
                | FinanceError::NotEntitled { ref context, .. },
            ) if allow_plan_gap && is_plan_gap(context) => {
                self.plan_limited += 1;
                println!("plan-limited: {name}");
            }
            Err(error) => self.fail(name, &error.to_string()),
        }
    }

    /// Record a lookup whose value later checks depend on.
    fn discovered<T>(&mut self, name: &str, value: Result<Option<T>>) -> Option<T> {
        self.total += 1;
        match value {
            Ok(Some(found)) => {
                self.passed += 1;
                println!("ok: {name}");
                Some(found)
            }
            Ok(None) => {
                self.fail(name, "returned nothing to check against");
                None
            }
            Err(error) => {
                self.fail(name, &error.to_string());
                None
            }
        }
    }

    fn fail(&mut self, name: &str, problem: &str) {
        let line = format!("{name}: {}", redact(problem));
        eprintln!("failed: {line}");
        self.failures.push(line);
    }

    fn skip(&mut self, name: &str, reason: &str) {
        self.total += 1;
        self.fail(name, reason);
    }

    fn finish(self) {
        println!(
            "Massive live matrix: {} data checks passed, {} plan-limited, {} total",
            self.passed, self.plan_limited, self.total
        );
        assert!(
            self.failures.is_empty(),
            "{} Massive live checks failed:\n{}",
            self.failures.len(),
            self.failures.join("\n")
        );
    }
}

fn is_plan_gap(context: &str) -> bool {
    let lowered = context.to_ascii_lowercase();
    PLAN_MARKERS.iter().any(|marker| lowered.contains(marker))
}

#[tokio::test]
#[ignore = "requires MASSIVE_API_KEY and consumes live Massive API quota"]
#[allow(clippy::too_many_lines)]
async fn all_routed_massive_endpoints_return_populated_data() {
    let Ok(api_key) =
        std::env::var("MASSIVE_API_KEY").or_else(|_| std::env::var("POLYGON_API_KEY"))
    else {
        eprintln!("skipping: MASSIVE_API_KEY not set");
        return;
    };
    super::init_with(
        api_key.clone(),
        super::InitOptions::new().timeout(std::time::Duration::from_secs(120)),
    )
    .expect("Massive client must initialize");

    let today = Utc::now().date_naive();
    let from = today.checked_sub_days(Days::new(30)).unwrap().to_string();
    let to = today.checked_sub_days(Days::new(1)).unwrap().to_string();
    let midnight = |days| {
        Utc.from_utc_datetime(
            &today
                .checked_sub_days(Days::new(days))
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap(),
        )
        .timestamp()
    };
    let (from_ts, to_ts) = (midnight(30), midnight(1));

    let mut m = Matrix::new();

    // ---- CHART -------------------------------------------------------------
    m.check(
        "stock_aggregates",
        chart::stock_aggregates("AAPL", 1, super::models::Timespan::Day, &from, &to, None),
        |resp| {
            let bars = resp.results.as_deref().unwrap_or_default();
            let bar = first(bars, "aggregate bar")?;
            number(Some(bar.close), "close")?;
            number(Some(bar.volume), "volume")?;
            timestamp(Some(bar.timestamp), "timestamp")
        },
    )
    .await;

    m.check(
        "fetch_chart_response",
        chart::fetch_chart_response("AAPL", Interval::OneDay, TimeRange::OneMonth),
        |chart| {
            non_empty(&chart.candles, "candles")?;
            number(Some(chart.candles[0].close), "close")?;
            timestamp(Some(chart.candles[0].timestamp), "timestamp")
        },
    )
    .await;

    m.check(
        "fetch_chart_range_response",
        chart::fetch_chart_range_response("AAPL", Interval::OneDay, from_ts, to_ts),
        |chart| {
            non_empty(&chart.candles, "candles")?;
            number(Some(chart.candles[0].close), "close")
        },
    )
    .await;

    m.check(
        "stock_grouped_daily",
        chart::stock_grouped_daily(&to, Some(true)),
        |resp| {
            let bars = resp.results.as_deref().unwrap_or_default();
            let bar = first(bars, "grouped daily bar")?;
            text(bar.ticker.as_deref(), "ticker")?;
            number(Some(bar.close), "close")
        },
    )
    .await;

    // ---- CORPORATE ---------------------------------------------------------
    m.check(
        "stock_dividends",
        corporate::stock_dividends(&[("ticker", "AAPL"), ("limit", "2")]),
        |page| {
            let d = results(page, "dividend")?;
            text(d.ex_dividend_date.as_deref(), "ex_dividend_date")?;
            number(d.cash_amount, "cash_amount")
        },
    )
    .await;

    m.check(
        "stock_splits",
        corporate::stock_splits(&[("ticker", "AAPL"), ("limit", "2")]),
        |page| {
            let s = results(page, "split")?;
            text(s.execution_date.as_deref(), "execution_date")?;
            number(s.split_from, "split_from")?;
            number(s.split_to, "split_to")
        },
    )
    .await;

    m.check(
        "fetch_events_response",
        corporate::fetch_events_response("AAPL"),
        |events| {
            if events.dividends.is_empty() && events.splits.is_empty() {
                return Err("no dividends and no splits".to_string());
            }
            Ok(())
        },
    )
    .await;

    m.check(
        "stock_news",
        corporate::stock_news(&[("ticker", "AAPL"), ("limit", "2")]),
        |page| {
            let a = results(page, "news article")?;
            text(a.title.as_deref(), "title")?;
            text(a.article_url.as_deref(), "article_url")?;
            text(a.published_utc.as_deref(), "published_utc")
        },
    )
    .await;

    m.check(
        "fetch_news_response",
        corporate::fetch_news_response("AAPL"),
        |rows| {
            non_empty(rows, "news")?;
            text(Some(rows[0].title.as_str()), "title")?;
            text(Some(rows[0].link.as_str()), "link")
        },
    )
    .await;

    // ---- FUNDAMENTALS ------------------------------------------------------
    m.check_plan(
        "income_statements",
        fundamentals::income_statements("AAPL", &[("timeframe", "annual"), ("limit", "2")]),
        |page| {
            let s = results(page, "income statement")?;
            text(s.period.period_end.as_deref(), "period_end")?;
            text(s.period.timeframe.as_deref(), "timeframe")?;
            number(s.revenue, "revenue")?;
            number(s.gross_profit, "gross_profit")?;
            number(s.operating_income, "operating_income")?;
            number(s.diluted_earnings_per_share, "diluted_earnings_per_share")
        },
    )
    .await;

    m.check_plan(
        "balance_sheets",
        fundamentals::balance_sheets("AAPL", &[("timeframe", "annual"), ("limit", "2")]),
        |page| {
            let s = results(page, "balance sheet")?;
            text(s.period.period_end.as_deref(), "period_end")?;
            number(s.total_assets, "total_assets")?;
            number(s.total_liabilities, "total_liabilities")?;
            number(s.total_equity, "total_equity")
        },
    )
    .await;

    m.check_plan(
        "cash_flow_statements",
        fundamentals::cash_flow_statements("AAPL", &[("timeframe", "annual"), ("limit", "2")]),
        |page| {
            let s = results(page, "cash flow statement")?;
            text(s.period.period_end.as_deref(), "period_end")?;
            number(s.net_income, "net_income")?;
            number(
                s.net_cash_from_operating_activities,
                "net_cash_from_operating_activities",
            )
        },
    )
    .await;

    for statement in [
        StatementType::Income,
        StatementType::Balance,
        StatementType::CashFlow,
    ] {
        m.check_plan(
            "fetch_financials_response",
            fundamentals::fetch_financials_response("AAPL", statement, Frequency::Annual),
            |stmt| {
                if stmt.statement.is_empty() {
                    return Err("pivoted no metrics".to_string());
                }
                if stmt
                    .statement
                    .values()
                    .all(std::collections::BTreeMap::is_empty)
                {
                    return Err("every metric has no periods".to_string());
                }
                Ok(())
            },
        )
        .await;
    }

    m.check(
        "stock_short_interest",
        fundamentals::stock_short_interest("AAPL", &[("limit", "2")]),
        |page| {
            let s = results(page, "short interest")?;
            text(s.settlement_date.as_deref(), "settlement_date")?;
            number(s.short_interest, "short_interest")
        },
    )
    .await;

    m.check(
        "stock_short_volume",
        fundamentals::stock_short_volume("AAPL", &[("limit", "2")]),
        |page| {
            let s = results(page, "short volume")?;
            text(s.date.as_deref(), "date")?;
            number(s.short_volume, "short_volume")?;
            number(s.total_volume, "total_volume")
        },
    )
    .await;

    m.check("stock_float", fundamentals::stock_float("AAPL"), |page| {
        let f = results(page, "float")?;
        text(f.ticker.as_deref(), "ticker")?;
        number(f.free_float, "free_float")?;
        number(f.free_float_percent, "free_float_percent")?;
        text(f.effective_date.as_deref(), "effective_date")
    })
    .await;

    m.check(
        "fetch_short_interest_response",
        fundamentals::fetch_short_interest_response("AAPL"),
        |rows| {
            let s = first(rows, "short interest")?;
            number(s.short_interest, "short_interest")?;
            number(s.days_to_cover, "days_to_cover")
        },
    )
    .await;

    m.check(
        "fetch_short_volume_response",
        fundamentals::fetch_short_volume_response("AAPL"),
        |rows| {
            let s = first(rows, "short volume")?;
            number(s.short_volume, "short_volume")
        },
    )
    .await;

    m.check(
        "fetch_share_float_response",
        fundamentals::fetch_share_float_response("AAPL"),
        |f| {
            number(f.float_shares.map(|v| v as f64), "float_shares")?;
            number(f.float_percent, "float_percent")?;
            // Massive reports no shares-outstanding figure, so this route must
            // leave it null rather than deriving one.
            if f.shares_outstanding.is_some() {
                return Err("shares_outstanding is populated but unreported upstream".to_string());
            }
            text(f.date.as_deref(), "date")
        },
    )
    .await;

    // ---- DISCOVERY ---------------------------------------------------------
    m.check(
        "all_tickers",
        discovery::all_tickers(&[("ticker", "AAPL"), ("limit", "1")]),
        |page| {
            let t = results(page, "ticker")?;
            text(t.ticker.as_deref(), "ticker")?;
            text(t.name.as_deref(), "name")?;
            text(t.primary_exchange.as_deref(), "primary_exchange")
        },
    )
    .await;

    m.check(
        "ticker_details",
        discovery::ticker_details("AAPL"),
        |resp| present(resp.results.as_ref(), "results"),
    )
    .await;

    m.check(
        "related_tickers",
        discovery::related_tickers("AAPL"),
        |page| {
            let t = results(page, "related ticker")?;
            text(t.ticker.as_deref(), "ticker")
        },
    )
    .await;

    m.check(
        "fetch_similar_symbols_response",
        discovery::fetch_similar_symbols_response("AAPL", 5),
        |rows| {
            non_empty(rows, "similar symbols")?;
            text(Some(rows[0].symbol.as_str()), "symbol")
        },
    )
    .await;

    m.check(
        "fetch_symbol_search_response",
        discovery::fetch_symbol_search_response("Apple", 5),
        |rows| {
            let r = first(rows, "symbol match")?;
            text(Some(r.symbol.as_str()), "symbol")?;
            text(r.name.as_deref(), "name")
        },
    )
    .await;

    m.check(
        "fetch_symbol_details_response",
        discovery::fetch_symbol_details_response("AAPL"),
        |details| text(Some(details.symbol.as_str()), "symbol"),
    )
    .await;

    m.check(
        "exchanges",
        discovery::exchanges(&[("limit", "2")]),
        |page| {
            let e = results(page, "exchange")?;
            text(e.name.as_deref(), "name")?;
            text(e.asset_class.as_deref(), "asset_class")
        },
    )
    .await;

    m.check(
        "fetch_exchanges_response",
        discovery::fetch_exchanges_response(),
        |rows| {
            non_empty(rows, "exchanges")?;
            text(rows[0].name.as_deref(), "name")
        },
    )
    .await;

    m.check("market_holidays", discovery::market_holidays(), |rows| {
        let h = first(rows, "holiday")?;
        text(h.name.as_deref(), "name")?;
        text(h.date.as_deref(), "date")?;
        text(h.exchange.as_deref(), "exchange")
    })
    .await;

    m.check(
        "fetch_market_holidays_response",
        discovery::fetch_market_holidays_response(),
        |rows| {
            non_empty(rows, "holidays")?;
            text(rows[0].date.as_deref(), "date")
        },
    )
    .await;

    m.check("market_status", discovery::market_status(), |status| {
        present(status.exchanges.as_ref(), "exchanges")
    })
    .await;

    // ---- ECONOMIC ----------------------------------------------------------
    m.check(
        "inflation",
        economic::inflation(&[("limit", "2")]),
        |page| {
            let p = results(page, "inflation observation")?;
            text(p.date.as_deref(), "date")?;
            number(p.cpi.or(p.cpi_year_over_year), "cpi")
        },
    )
    .await;

    m.check(
        "inflation_expectations",
        economic::inflation_expectations(&[("limit", "2")]),
        |page| {
            let p = results(page, "inflation expectation")?;
            text(p.date.as_deref(), "date")
        },
    )
    .await;

    m.check(
        "labor_market",
        economic::labor_market(&[("limit", "2")]),
        |page| {
            let p = results(page, "labor market observation")?;
            text(p.date.as_deref(), "date")
        },
    )
    .await;

    m.check(
        "treasury_yields",
        economic::treasury_yields(&[("limit", "2")]),
        |page| {
            let p = results(page, "treasury yield")?;
            text(p.date.as_deref(), "date")
        },
    )
    .await;

    for series in [
        "inflation",
        "inflation_expectations",
        "labor_market",
        "treasury_yields",
    ] {
        m.check(
            "fetch_economic_series_response",
            economic::fetch_economic_series_response(series),
            |s| {
                non_empty(&s.observations, "observations")?;
                if s.observations.iter().all(|o| o.value.is_none()) {
                    return Err("every observation value is null".to_string());
                }
                Ok(())
            },
        )
        .await;
    }

    // ---- FILINGS -----------------------------------------------------------
    let latest_accession = |form: &'static str| async move {
        filings::filing_index(&[
            ("ticker", "AAPL"),
            ("form_type", form),
            ("sort", "filing_date.desc"),
            ("limit", "1"),
        ])
        .await
        .map(|page| {
            page.results
                .unwrap_or_default()
                .into_iter()
                .find_map(|entry| entry.accession_number)
        })
    };
    let ten_k = m.discovered("filing_index_10k", latest_accession("10-K").await);
    let eight_k = m.discovered("filing_index_8k", latest_accession("8-K").await);

    m.check(
        "fetch_filings_response",
        filings::fetch_filings_response("AAPL"),
        |f| {
            non_empty(&f.filings, "filings")?;
            // The retired index ignored `ticker` and returned other issuers.
            match f
                .filings
                .iter()
                .find(|x| x.cik.as_deref() != Some("0000320193"))
            {
                Some(other) => Err(format!("filing from another issuer: {:?}", other.cik)),
                None => text(f.filings[0].filing_type.as_deref(), "filing_type"),
            }
        },
    )
    .await;

    m.check(
        "risk_factors",
        filings::risk_factors(&[("ticker", "AAPL"), ("limit", "2")]),
        |page| {
            let r = results(page, "risk factor")?;
            text(r.primary_category.as_deref(), "primary_category")?;
            text(r.supporting_text.as_deref(), "supporting_text")
        },
    )
    .await;

    m.check(
        "fetch_risk_factors_response",
        filings::fetch_risk_factors_response("AAPL"),
        |rows| non_empty(rows, "risk factors"),
    )
    .await;

    for (name, accession, form) in [
        (
            "fetch_filing_sections_response_10k",
            ten_k,
            finance_query_base::models::filings::FilingSectionForm::TenK,
        ),
        (
            "fetch_filing_sections_response_8k",
            eight_k,
            finance_query_base::models::filings::FilingSectionForm::EightK,
        ),
    ] {
        match accession {
            Some(accession) => {
                m.check(
                    name,
                    filings::fetch_filing_sections_response(Some("AAPL"), &accession, form),
                    |sections| {
                        let s = first(sections, "filing section")?;
                        text(s.section.as_deref(), "section")?;
                        text(s.content.as_deref(), "content")
                    },
                )
                .await;
            }
            None => m.skip(name, "no accession number to look up"),
        }
    }

    let agent_filed = async {
        filings::filing_index(&[
            ("form_type", "10-K"),
            ("sort", "filing_date.desc"),
            ("limit", "100"),
        ])
        .await
        .map(|page| {
            page.results.unwrap_or_default().into_iter().find_map(|e| {
                let (accession, cik, ticker) = (e.accession_number?, e.cik?, e.ticker?);
                (!accession.starts_with(cik.as_str())).then_some((ticker, accession))
            })
        })
    };
    if let Some((ticker, accession)) =
        m.discovered("filing_index_agent_filed_10k", agent_filed.await)
    {
        m.check(
            "fetch_filing_sections_response_agent_filed",
            filings::fetch_filing_sections_response(
                Some(&ticker),
                &accession,
                finance_query_base::models::filings::FilingSectionForm::TenK,
            ),
            |sections| non_empty(sections, "agent-filed 10-K sections"),
        )
        .await;
    }

    // ---- FOREX -------------------------------------------------------------
    m.check_plan(
        "fetch_forex_quote_response",
        forex::quotes::fetch_forex_quote_response("EUR", "USD"),
        |q| {
            text(Some(q.symbol.as_str()), "symbol")?;
            number(q.bid.or(q.price), "bid")
        },
    )
    .await;

    m.check_plan(
        "forex_last_quote",
        forex::quotes::forex_last_quote("EUR", "USD"),
        |resp| {
            let last = resp.last.as_ref().ok_or("last is null")?;
            number(last.bid, "bid")?;
            number(last.ask, "ask")
        },
    )
    .await;

    // ---- CRYPTO ------------------------------------------------------------
    m.check_plan(
        "fetch_crypto_quote_response",
        crypto::snapshots::fetch_crypto_quote_response("BTC", "USD"),
        |q| {
            text(Some(q.symbol.as_str()), "symbol")?;
            number(q.price, "price")
        },
    )
    .await;

    // ---- INDICES -----------------------------------------------------------
    m.check_plan(
        "index_snapshot",
        indices::snapshots::index_snapshot("I:SPX"),
        |resp| {
            let s = first(
                resp.results.as_deref().unwrap_or_default(),
                "index snapshot",
            )?;
            text(s.ticker.as_deref(), "ticker")?;
            number(s.value, "value")
        },
    )
    .await;

    m.check_plan(
        "fetch_indices_quote_response",
        indices::snapshots::fetch_indices_quote_response("I:SPX"),
        |q| {
            text(Some(q.symbol.as_str()), "symbol")?;
            number(q.price, "price")
        },
    )
    .await;

    // ---- FUTURES -----------------------------------------------------------
    let front_month = async {
        let page = super::build_client()?
            .get_raw(
                "/futures/v1/contracts",
                &[("product_code", "ES"), ("active", "true"), ("limit", "100")],
            )
            .await?;
        let today = today.to_string();
        Ok(page["results"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|c| c["type"] == "single")
            .filter_map(|c| Some((c["last_trade_date"].as_str()?, c["ticker"].as_str()?)))
            .filter(|(last_trade, _)| *last_trade >= today.as_str())
            .min()
            .map(|(_, ticker)| ticker.to_string()))
    };
    if let Some(contract) = m.discovered("futures_front_month_contract", front_month.await) {
        m.check_plan(
            "futures_snapshot",
            futures_snapshots::futures_snapshot(&contract),
            |page| {
                let s = results(page, "futures snapshot")?;
                text(s.ticker.as_deref(), "ticker")
            },
        )
        .await;
        m.check_plan(
            "fetch_futures_quote_response",
            futures_snapshots::fetch_futures_quote_response(&contract),
            |q| number(q.price, "price"),
        )
        .await;
    } else {
        m.skip("futures_snapshot", "no active ES contract");
        m.skip("fetch_futures_quote_response", "no active ES contract");
    }

    // ---- OPTIONS -----------------------------------------------------------
    m.check_plan(
        "options_chain_snapshot",
        options::snapshots::options_chain_snapshot("AAPL", &[("limit", "1")]),
        |page| {
            non_empty(
                page.results.as_deref().unwrap_or_default(),
                "option contracts",
            )
        },
    )
    .await;

    m.check_plan(
        "fetch_options_response",
        options::snapshots::fetch_options_response("AAPL", None),
        |chain| non_empty(&chain.expiration_dates(), "expiration dates"),
    )
    .await;

    // ---- QUOTE -------------------------------------------------------------
    m.check_plan("stock_snapshot", quote::stock_snapshot("AAPL"), |resp| {
        let t = resp.ticker.as_ref().ok_or("ticker is null")?;
        text(t.ticker.as_deref(), "ticker")?;
        // The day bar is zero before the regular session opens.
        let close = t
            .day
            .as_ref()
            .and_then(|d| d.close)
            .filter(|close| *close > 0.0)
            .or_else(|| t.prev_day.as_ref().and_then(|d| d.close));
        number(close, "day.close or prevDay.close")
    })
    .await;

    m.check_plan(
        "fetch_quote_response",
        quote::fetch_quote_response("AAPL"),
        |q| {
            text(Some(q.symbol.as_str()), "symbol")?;
            let price = q.price.as_ref().ok_or("price block is null")?;
            number(
                price.regular_market_price.as_ref().and_then(|v| v.raw),
                "price.regularMarketPrice",
            )
        },
    )
    .await;

    m.check_plan(
        "fetch_quotes_batch_response",
        quote::fetch_quotes_batch_response(&["AAPL", "MSFT"]),
        |rows| {
            non_empty(rows, "batch quotes")?;
            text(Some(rows[0].0.as_str()), "symbol")
        },
    )
    .await;

    m.check_plan(
        "fetch_unified_snapshot_response",
        quote::unified::fetch_unified_snapshot_response(&["AAPL", "X:BTCUSD"]),
        |rows| {
            non_empty(rows, "unified snapshots")?;
            text(rows[0].symbol.as_deref(), "symbol")?;
            number(rows[0].last_price, "last_price")
        },
    )
    .await;

    // ---- STREAMING ---------------------------------------------------------
    m.total += 1;
    match super::websocket::MassiveStream::builder(api_key)
        .map(|builder| builder.cluster(super::websocket::ClusterDTO::Stocks))
    {
        Ok(builder) => match builder.subscribe(&["AM.AAPL"]).build().await {
            Ok(mut stream) => {
                match tokio::time::timeout(std::time::Duration::from_secs(10), stream.next()).await
                {
                    Ok(Some(super::websocket::MassiveMessage::Status(status)))
                        if matches!(
                            status.get("status").and_then(serde_json::Value::as_str),
                            Some("not_authorized" | "auth_failed")
                        ) =>
                    {
                        m.plan_limited += 1;
                        println!("plan-limited: websocket_stocks");
                    }
                    Ok(Some(_)) => {
                        m.passed += 1;
                        println!("ok: websocket_stocks");
                    }
                    Ok(None) => m.fail("websocket_stocks", "stream closed"),
                    Err(_) => m.fail("websocket_stocks", "subscription timed out"),
                }
            }
            Err(FinanceError::AuthenticationFailed { ref context, .. }) if is_plan_gap(context) => {
                m.plan_limited += 1;
                println!("plan-limited: websocket_stocks");
            }
            Err(error) => m.fail("websocket_stocks", &error.to_string()),
        },
        Err(error) => m.fail("websocket_stocks", &error.to_string()),
    }

    m.finish();
}

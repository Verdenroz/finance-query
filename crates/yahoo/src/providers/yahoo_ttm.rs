//! Locally computed TTM metrics from Yahoo's trailing series, quarterly
//! balance sheet and quote data.

use chrono::NaiveDate;
use finance_query_base::init;
use std::collections::{BTreeMap, BTreeSet};

use crate::adapters::yahoo::client::YahooClient;
use finance_query_base::error::Result;
use finance_query_base::models::fundamentals::{
    DefaultKeyStatistics, FinancialRatiosTtm, KeyMetricsTtm,
};
use finance_query_base::models::quote::QuoteSummaryResponse;
use finance_query_base::models::quote::price::Price;
use finance_query_types::constants::fundamental_types::*;

type Statement = BTreeMap<String, BTreeMap<NaiveDate, f64>>;

#[derive(Default)]
struct Facts {
    price: Option<f64>,
    market_cap: Option<f64>,
    /// The listing trades in a different currency than the company reports in
    /// (an ADR or other cross-listing), so quote values can't be set against
    /// statement values.
    currencies_differ: bool,
    shares_outstanding: Option<f64>,
    dividend_yield: Option<f64>,
    revenue: Option<f64>,
    cost_of_revenue: Option<f64>,
    gross_profit: Option<f64>,
    operating_income: Option<f64>,
    ebit: Option<f64>,
    ebitda: Option<f64>,
    net_income: Option<f64>,
    interest_expense: Option<f64>,
    diluted_eps: Option<f64>,
    capex: Option<f64>,
    total_assets: Option<f64>,
    prior_total_assets: Option<f64>,
    current_assets: Option<f64>,
    current_liabilities: Option<f64>,
    total_debt: Option<f64>,
    cash: Option<f64>,
    stockholders_equity: Option<f64>,
    inventory: Option<f64>,
    prior_inventory: Option<f64>,
    receivables: Option<f64>,
    prior_receivables: Option<f64>,
    payables: Option<f64>,
    prior_payables: Option<f64>,
}

/// Income and cash-flow fields read from the trailing series.
const TRAILING_FIELDS: &[&str] = &[
    TOTAL_REVENUE,
    COST_OF_REVENUE,
    GROSS_PROFIT,
    OPERATING_INCOME,
    EBIT,
    EBITDA,
    RECONCILED_DEPRECIATION,
    NET_INCOME,
    INTEREST_EXPENSE,
    DILUTED_EPS,
    CAPITAL_EXPENDITURE,
];

/// Balance-sheet fields read at the trailing period end and a year before.
const BALANCE_FIELDS: &[&str] = &[
    TOTAL_ASSETS,
    CURRENT_ASSETS,
    CURRENT_LIABILITIES,
    TOTAL_DEBT,
    CASH_AND_CASH_EQUIVALENTS,
    STOCKHOLDERS_EQUITY,
    INVENTORY,
    ACCOUNTS_RECEIVABLE,
    ACCOUNTS_PAYABLE,
];

/// Days a period end may trail the newest trailing point: about one quarter.
/// Yahoo keeps a stale fiscal-year-end point beside the latest one.
const MAX_PERIOD_LAG_DAYS: i64 = 100;

/// Days back a balance can sit and still be the year-ago one; the slack covers
/// 52/53-week fiscal years, whose year-ago quarter is 364 or 371 days back.
const YEAR_AGO_DAYS: std::ops::RangeInclusive<i64> = 350..=380;

async fn gather_facts(client: &YahooClient, symbol: &str) -> Result<Facts> {
    let (quote, trailing, balance) = tokio::try_join!(
        crate::adapters::yahoo::quote::summary::fetch_summary(client, symbol),
        client.get_series(symbol, &[("trailing", "TTM")], TRAILING_FIELDS),
        client.get_series(symbol, &[("quarterly", "3M")], BALANCE_FIELDS),
    )?;
    Ok(facts_from(&quote, &trailing, &balance))
}

/// Shares across every class. `sharesOutstanding` counts only the listed
/// class, which understates multi-class companies such as GOOGL or BRK-B.
pub(super) fn company_shares(stats: &DefaultKeyStatistics) -> Option<i64> {
    [&stats.implied_shares_outstanding, &stats.shares_outstanding]
        .into_iter()
        .find_map(|count| count.as_ref().and_then(|v| v.raw).filter(|&n| n > 0))
}

/// Facts for the latest trailing period: income, cash-flow and balance values
/// at its [`period_end`], plus balances a year before it.
fn facts_from(quote: &QuoteSummaryResponse, trailing: &Statement, balance: &Statement) -> Facts {
    let shares_outstanding = quote
        .default_key_statistics
        .as_deref()
        .and_then(company_shares)
        .map(|r| r as f64);
    let price_data: Option<&Price> = quote.price.as_deref();
    let quote_currency = price_data.and_then(|p| p.currency.as_deref());
    let reporting_currency = quote
        .financial_data
        .as_ref()
        .and_then(|d| d.financial_currency.as_deref());
    // Compared exactly: Yahoo writes minor units in lower case ("GBp" pence,
    // "ZAc" cents), which are 100x the reporting currency's major unit.
    let currencies_differ = quote_currency
        .zip(reporting_currency)
        .is_some_and(|(q, r)| q != r);

    let current = period_end(trailing);
    let flow = |metric| current.and_then(|d| value_at(trailing, metric, d));
    let prior = current.and_then(|c| {
        sorted_dates(balance, TOTAL_ASSETS)
            .into_iter()
            .find(|d| YEAR_AGO_DAYS.contains(&(c - *d).num_days()))
    });
    let at = |date: Option<NaiveDate>, metric| date.and_then(|d| value_at(balance, metric, d));

    Facts {
        price: price_data.and_then(Price::current_price),
        market_cap: price_data
            .and_then(|p| p.market_cap.as_ref())
            .and_then(|v| v.raw)
            .map(|r| r as f64),
        currencies_differ,
        shares_outstanding,
        dividend_yield: quote
            .summary_detail
            .as_ref()
            .and_then(|s| s.dividend_yield.as_ref())
            .and_then(|v| v.raw),
        revenue: flow(TOTAL_REVENUE),
        cost_of_revenue: flow(COST_OF_REVENUE),
        gross_profit: flow(GROSS_PROFIT),
        operating_income: flow(OPERATING_INCOME),
        ebit: flow(EBIT),
        ebitda: flow(EBITDA).or_else(|| add(flow(EBIT), flow(RECONCILED_DEPRECIATION))),
        net_income: flow(NET_INCOME),
        interest_expense: flow(INTEREST_EXPENSE),
        diluted_eps: flow(DILUTED_EPS),
        capex: flow(CAPITAL_EXPENDITURE).map(f64::abs),
        total_assets: at(current, TOTAL_ASSETS),
        prior_total_assets: at(prior, TOTAL_ASSETS),
        current_assets: at(current, CURRENT_ASSETS),
        current_liabilities: at(current, CURRENT_LIABILITIES),
        total_debt: at(current, TOTAL_DEBT),
        cash: at(current, CASH_AND_CASH_EQUIVALENTS),
        stockholders_equity: at(current, STOCKHOLDERS_EQUITY),
        inventory: at(current, INVENTORY),
        prior_inventory: at(prior, INVENTORY),
        receivables: at(current, ACCOUNTS_RECEIVABLE),
        prior_receivables: at(prior, ACCOUNTS_RECEIVABLE),
        payables: at(current, ACCOUNTS_PAYABLE),
        prior_payables: at(prior, ACCOUNTS_PAYABLE),
    }
}

pub(super) async fn fetch_key_metrics_ttm(
    client: &YahooClient,
    symbol: &str,
) -> Result<KeyMetricsTtm> {
    let f = gather_facts(client, symbol).await?;
    Ok(key_metrics_from_facts(symbol, &f))
}

fn key_metrics_from_facts(symbol: &str, f: &Facts) -> KeyMetricsTtm {
    let enterprise_value =
        add(f.comparable_market_cap(), f.total_debt).and_then(|v| sub(Some(v), f.cash));
    let book_value_per_share = div(f.stockholders_equity, f.comparable_shares());
    let average_receivables = average(f.receivables, f.prior_receivables);
    let average_payables = average(f.payables, f.prior_payables);
    let average_inventory = average(f.inventory, f.prior_inventory);
    let days_of_sales_outstanding = days(average_receivables, f.revenue);
    let days_of_inventory_outstanding = days(average_inventory, f.cost_of_revenue);
    let days_of_payables_outstanding = days(average_payables, f.cost_of_revenue);
    let operating_cycle = add(days_of_sales_outstanding, days_of_inventory_outstanding);
    let cash_conversion_cycle =
        operating_cycle.and_then(|c| sub(Some(c), days_of_payables_outstanding));

    init!(KeyMetricsTtm {
        symbol: Some(symbol.to_string()),
        market_cap: f.market_cap,
        enterprise_value,
        ev_to_sales: div(enterprise_value, f.revenue),
        ev_to_ebitda: div(enterprise_value, f.ebitda),
        current_ratio: div(f.current_assets, f.current_liabilities),
        working_capital: sub(f.current_assets, f.current_liabilities),
        graham_number: f
            .diluted_eps
            .zip(book_value_per_share)
            .map(|(eps, bvps)| (22.5 * eps * bvps).max(0.0).sqrt()),
        return_on_assets: div(f.net_income, f.total_assets),
        return_on_equity: div(f.net_income, f.stockholders_equity),
        earnings_yield: div(f.diluted_eps, f.comparable_price()),
        capex_to_revenue: div(f.capex, f.revenue),
        average_receivables,
        average_payables,
        average_inventory,
        days_of_sales_outstanding,
        days_of_inventory_outstanding,
        days_of_payables_outstanding,
        operating_cycle,
        cash_conversion_cycle,
        ..Default::default()
    })
}

pub(super) async fn fetch_ratios_ttm(
    client: &YahooClient,
    symbol: &str,
) -> Result<FinancialRatiosTtm> {
    let f = gather_facts(client, symbol).await?;
    Ok(ratios_from_facts(symbol, &f))
}

fn ratios_from_facts(symbol: &str, f: &Facts) -> FinancialRatiosTtm {
    let shares = f.comparable_shares();
    let book_value_per_share = div(f.stockholders_equity, shares);
    let average_receivables = average(f.receivables, f.prior_receivables);
    let average_payables = average(f.payables, f.prior_payables);
    let average_inventory = average(f.inventory, f.prior_inventory);
    let average_total_assets = average(f.total_assets, f.prior_total_assets);

    init!(FinancialRatiosTtm {
        symbol: Some(symbol.to_string()),
        gross_profit_margin: div(f.gross_profit, f.revenue),
        operating_profit_margin: div(f.operating_income, f.revenue),
        net_profit_margin: div(f.net_income, f.revenue),
        receivables_turnover: div(f.revenue, average_receivables),
        payables_turnover: div(f.cost_of_revenue, average_payables),
        inventory_turnover: div(f.cost_of_revenue, average_inventory),
        asset_turnover: div(f.revenue, average_total_assets),
        current_ratio: div(f.current_assets, f.current_liabilities),
        quick_ratio: sub(f.current_assets, f.inventory)
            .and_then(|qa| div(Some(qa), f.current_liabilities)),
        price_to_earnings_ratio: div(f.comparable_price(), f.diluted_eps),
        price_to_book_ratio: div(f.comparable_price(), book_value_per_share),
        price_to_sales_ratio: div(f.comparable_market_cap(), f.revenue),
        debt_to_equity_ratio: div(f.total_debt, f.stockholders_equity),
        interest_coverage_ratio: f
            .interest_expense
            .filter(|v| *v != 0.0)
            .and_then(|ie| div(f.ebit, Some(ie.abs()))),
        dividend_yield: f.dividend_yield,
        book_value_per_share,
        revenue_per_share: div(f.revenue, shares),
        net_income_per_share: div(f.net_income, shares),
        ..Default::default()
    })
}

impl Facts {
    /// Quote values that statement values may be set against: none when the
    /// listing's currency differs from the reporting currency.
    fn comparable_price(&self) -> Option<f64> {
        self.price.filter(|_| !self.currencies_differ)
    }

    fn comparable_market_cap(&self) -> Option<f64> {
        self.market_cap.filter(|_| !self.currencies_differ)
    }

    /// A cross-listing's share count may be in depositary units, which don't
    /// match the per-share figures in the company's statements.
    fn comparable_shares(&self) -> Option<f64> {
        self.shares_outstanding.filter(|_| !self.currencies_differ)
    }
}

/// The latest date with both revenue and net income, or else the latest date
/// the most trailing series share; `None` when that date trails the newest
/// trailing point by more than [`MAX_PERIOD_LAG_DAYS`].
fn period_end(trailing: &Statement) -> Option<NaiveDate> {
    let newest = *trailing.values().filter_map(|m| m.keys().max()).max()?;
    shared_period_end(trailing).filter(|end| (newest - *end).num_days() <= MAX_PERIOD_LAG_DAYS)
}

fn shared_period_end(trailing: &Statement) -> Option<NaiveDate> {
    let dates = |metric| {
        trailing
            .get(metric)
            .map(|m| m.keys().copied().collect::<BTreeSet<_>>())
    };
    let both = dates(TOTAL_REVENUE)
        .zip(dates(NET_INCOME))
        .and_then(|(revenue, net_income)| revenue.intersection(&net_income).max().copied());
    both.or_else(|| {
        let mut shared: BTreeMap<NaiveDate, usize> = BTreeMap::new();
        for date in trailing.values().flat_map(|m| m.keys()) {
            *shared.entry(*date).or_default() += 1;
        }
        shared
            .into_iter()
            .max_by_key(|&(date, count)| (count, date))
            .map(|(date, _)| date)
    })
}

fn sorted_dates(stmt: &Statement, metric: &str) -> Vec<NaiveDate> {
    let mut dates: Vec<NaiveDate> = stmt
        .get(metric)
        .map(|m| m.keys().copied().collect())
        .unwrap_or_default();
    dates.sort_by(|a, b| b.cmp(a));
    dates
}

fn value_at(stmt: &Statement, metric: &str, date: NaiveDate) -> Option<f64> {
    stmt.get(metric).and_then(|m| m.get(&date)).copied()
}

fn add(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    Some(a? + b?)
}

fn sub(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    Some(a? - b?)
}

fn div(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    let a = a?;
    let b = b?;
    (b != 0.0).then_some(a / b)
}

fn average(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    Some((a? + b?) / 2.0)
}

/// `average / per_period * 365`, the standard days-outstanding formula.
fn days(average: Option<f64>, per_period: Option<f64>) -> Option<f64> {
    div(average, per_period).map(|r| r * 365.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_facts() -> Facts {
        Facts {
            price: Some(200.0),
            market_cap: Some(200e9),
            currencies_differ: false,
            shares_outstanding: Some(1e9),
            dividend_yield: Some(0.005),
            revenue: Some(100e9),
            cost_of_revenue: Some(60e9),
            gross_profit: Some(40e9),
            operating_income: Some(30e9),
            ebit: Some(30e9),
            ebitda: Some(35e9),
            net_income: Some(25e9),
            interest_expense: Some(1e9),
            diluted_eps: Some(25.0),
            capex: Some(5e9),
            total_assets: Some(300e9),
            prior_total_assets: Some(280e9),
            current_assets: Some(120e9),
            current_liabilities: Some(60e9),
            total_debt: Some(80e9),
            cash: Some(50e9),
            stockholders_equity: Some(150e9),
            inventory: Some(10e9),
            prior_inventory: Some(8e9),
            receivables: Some(20e9),
            prior_receivables: Some(18e9),
            payables: Some(15e9),
            prior_payables: Some(13e9),
        }
    }

    fn approx(a: Option<f64>, b: f64) {
        assert!(
            a.is_some_and(|v| (v - b).abs() < 1e-6),
            "expected {b}, got {a:?}"
        );
    }

    #[test]
    fn key_metrics_match_hand_computed_values() {
        let metrics = key_metrics_from_facts("AAPL", &fixture_facts());
        approx(metrics.enterprise_value, 230e9);
        approx(metrics.ev_to_sales, 2.3);
        approx(metrics.current_ratio, 2.0);
        approx(metrics.working_capital, 60e9);
        approx(metrics.return_on_assets, 25.0 / 300.0);
        approx(metrics.return_on_equity, 25.0 / 150.0);
        approx(metrics.earnings_yield, 0.125);
        approx(metrics.capex_to_revenue, 0.05);
        // graham_number = sqrt(22.5 * eps * book_value_per_share) = sqrt(22.5 * 25 * 150)
        approx(metrics.graham_number, 84375f64.sqrt());
        approx(metrics.average_receivables, 19e9);
        approx(metrics.days_of_sales_outstanding, 19.0 / 100.0 * 365.0);
        approx(metrics.cash_conversion_cycle, 38.933_333_333_333_33);
    }

    #[test]
    fn ratios_match_hand_computed_values() {
        let ratios = ratios_from_facts("AAPL", &fixture_facts());
        approx(ratios.gross_profit_margin, 0.4);
        approx(ratios.net_profit_margin, 0.25);
        approx(ratios.current_ratio, 2.0);
        approx(ratios.quick_ratio, 110.0 / 60.0);
        approx(ratios.price_to_earnings_ratio, 8.0);
        approx(ratios.price_to_book_ratio, 200.0 / 150.0);
        approx(ratios.price_to_sales_ratio, 2.0);
        approx(ratios.debt_to_equity_ratio, 80.0 / 150.0);
        approx(ratios.interest_coverage_ratio, 30.0);
        approx(ratios.dividend_yield, 0.005);
        approx(ratios.book_value_per_share, 150.0);
        approx(ratios.revenue_per_share, 100.0);
        approx(ratios.net_income_per_share, 25.0);
        approx(ratios.receivables_turnover, 100.0 / 19.0);
        approx(ratios.inventory_turnover, 60.0 / 9.0);
    }

    #[test]
    fn missing_inputs_stay_none_rather_than_panic() {
        let empty = Facts::default();
        let metrics = key_metrics_from_facts("AAPL", &empty);
        assert_eq!(metrics.enterprise_value, None);
        assert_eq!(metrics.current_ratio, None);
        assert_eq!(metrics.graham_number, None);
        let ratios = ratios_from_facts("AAPL", &empty);
        assert_eq!(ratios.gross_profit_margin, None);
        assert_eq!(ratios.price_to_earnings_ratio, None);
    }

    fn statement(series: &[(&str, &[(&str, f64)])]) -> Statement {
        series
            .iter()
            .map(|(metric, points)| {
                let points = points
                    .iter()
                    .map(|(d, v)| (d.parse().unwrap(), *v))
                    .collect();
                (metric.to_string(), points)
            })
            .collect()
    }

    #[test]
    fn key_metrics_ev_to_ebitda_divides_enterprise_value_by_ebitda() {
        let metrics = key_metrics_from_facts("AAPL", &fixture_facts());
        approx(metrics.ev_to_ebitda, 230.0 / 35.0);
    }

    #[test]
    fn flows_come_from_the_latest_trailing_period_only() {
        let trailing = statement(&[
            (TOTAL_REVENUE, &[("2026-09-30", 100.0)]),
            (NET_INCOME, &[("2025-06-30", 20.0), ("2026-09-30", 25.0)]),
            (DILUTED_EPS, &[("2026-06-30", 3.0)]),
            (EBIT, &[("2026-09-30", 30.0)]),
            (RECONCILED_DEPRECIATION, &[("2026-09-30", 5.0)]),
        ]);
        let f = facts_from(
            &QuoteSummaryResponse::default(),
            &trailing,
            &Statement::new(),
        );
        assert_eq!(f.revenue, Some(100.0));
        assert_eq!(f.net_income, Some(25.0));
        assert_eq!(f.diluted_eps, None);
        assert_eq!(f.ebitda, Some(35.0));
    }

    #[test]
    fn one_series_a_quarter_ahead_does_not_move_the_period() {
        let trailing = statement(&[
            (TOTAL_REVENUE, &[("2026-06-30", 100.0)]),
            (NET_INCOME, &[("2026-06-30", 20.0)]),
            (EBIT, &[("2026-06-30", 30.0), ("2026-09-30", 35.0)]),
        ]);
        let balance = statement(&[(TOTAL_ASSETS, &[("2026-06-30", 4.0), ("2026-09-30", 5.0)])]);
        let f = facts_from(&QuoteSummaryResponse::default(), &trailing, &balance);
        assert_eq!(f.revenue, Some(100.0));
        assert_eq!(f.ebit, Some(30.0));
        assert_eq!(f.total_assets, Some(4.0));
    }

    #[test]
    fn a_stale_shared_date_is_not_the_period() {
        let trailing = statement(&[
            (
                TOTAL_REVENUE,
                &[("2025-06-30", 90.0), ("2026-12-31", 100.0)],
            ),
            (NET_INCOME, &[("2025-06-30", 18.0), ("2026-09-30", 20.0)]),
        ]);
        let balance = statement(&[(TOTAL_ASSETS, &[("2025-06-30", 3.0)])]);
        let f = facts_from(&QuoteSummaryResponse::default(), &trailing, &balance);
        assert_eq!(f.revenue, None);
        assert_eq!(f.net_income, None);
        assert_eq!(f.total_assets, None);
    }

    #[test]
    fn without_revenue_and_net_income_the_most_shared_date_is_the_period() {
        let trailing = statement(&[
            (GROSS_PROFIT, &[("2026-06-30", 40.0)]),
            (EBIT, &[("2026-06-30", 30.0)]),
            (CAPITAL_EXPENDITURE, &[("2026-09-30", -5.0)]),
        ]);
        let f = facts_from(
            &QuoteSummaryResponse::default(),
            &trailing,
            &Statement::new(),
        );
        assert_eq!(f.gross_profit, Some(40.0));
        assert_eq!(f.capex, None);
    }

    #[test]
    fn balances_are_the_trailing_quarter_end_and_a_year_before() {
        let trailing = statement(&[(TOTAL_REVENUE, &[("2026-09-26", 100.0)])]);
        let balance = statement(&[(
            TOTAL_ASSETS,
            &[
                ("2025-09-27", 1.0),
                ("2025-12-27", 2.0),
                ("2026-06-27", 3.0),
                ("2026-09-26", 4.0),
            ],
        )]);
        let f = facts_from(&QuoteSummaryResponse::default(), &trailing, &balance);
        assert_eq!(f.total_assets, Some(4.0));
        assert_eq!(f.prior_total_assets, Some(1.0));
    }

    fn fixture_series(name: &str) -> Statement {
        let path = format!(
            "{}/../../tests/fixtures/yahoo/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        let json = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        crate::adapters::yahoo::fundamentals::parse::parse_series(json).unwrap()
    }

    #[test]
    fn msft_fixture_facts_share_the_september_2026_trailing_period() {
        let f = facts_from(
            &QuoteSummaryResponse::default(),
            &fixture_series("timeseries_trailing_msft.json"),
            &fixture_series("timeseries_quarterly_balance_msft.json"),
        );
        assert_eq!(f.revenue, Some(346_445e6));
        assert_eq!(f.gross_profit, Some(234_394e6));
        assert_eq!(f.net_income, Some(142_631e6));
        assert_eq!(f.diluted_eps, Some(19.16));
        assert_eq!(f.ebitda, Some(180_809e6 + 42_131e6));
        assert_eq!(f.capex, Some(135_921e6));
        assert_eq!(f.total_assets, Some(779_403e6));
        assert_eq!(f.prior_total_assets, Some(636_351e6));
        assert_eq!(f.stockholders_equity, Some(470_509e6));
    }

    fn quote_in(quote_currency: &str, reporting_currency: &str) -> QuoteSummaryResponse {
        let price = serde_json::from_value(serde_json::json!({ "currency": quote_currency }));
        let data = serde_json::from_value(serde_json::json!({
            "financialCurrency": reporting_currency
        }));
        init!(QuoteSummaryResponse {
            price: Some(Box::new(price.unwrap())),
            financial_data: Some(Box::new(data.unwrap())),
            ..Default::default()
        })
    }

    #[test]
    fn per_share_facts_use_the_company_wide_share_count() {
        let stats = serde_json::from_value(serde_json::json!({
            "sharesOutstanding": { "raw": 5_888_000_000_i64 },
            "impliedSharesOutstanding": { "raw": 12_294_000_000_i64 }
        }));
        let quote = init!(QuoteSummaryResponse {
            default_key_statistics: Some(Box::new(stats.unwrap())),
            ..Default::default()
        });
        let none = Statement::new();

        assert_eq!(
            facts_from(&quote, &none, &none).shares_outstanding,
            Some(12_294e6)
        );
    }

    #[test]
    fn an_empty_or_zero_implied_count_falls_back_to_the_listed_class() {
        let none = Statement::new();
        for implied in [serde_json::json!({}), serde_json::json!({ "raw": 0 })] {
            let stats = serde_json::from_value(serde_json::json!({
                "sharesOutstanding": { "raw": 14_532_182_000_i64 },
                "impliedSharesOutstanding": implied
            }));
            let quote = init!(QuoteSummaryResponse {
                default_key_statistics: Some(Box::new(stats.unwrap())),
                ..Default::default()
            });

            assert_eq!(
                facts_from(&quote, &none, &none).shares_outstanding,
                Some(14_532_182e3)
            );
        }
    }

    #[test]
    fn a_listing_in_another_currency_than_the_statements_is_flagged() {
        let none = Statement::new();
        assert!(facts_from(&quote_in("USD", "TWD"), &none, &none).currencies_differ);
        assert!(facts_from(&quote_in("GBp", "GBP"), &none, &none).currencies_differ);
        assert!(!facts_from(&quote_in("USD", "USD"), &none, &none).currencies_differ);
        assert!(!facts_from(&QuoteSummaryResponse::default(), &none, &none).currencies_differ);
    }

    #[test]
    fn mixed_currency_ratios_are_none_and_statement_ratios_stay() {
        let f = Facts {
            currencies_differ: true,
            ..fixture_facts()
        };
        let ratios = ratios_from_facts("TSM", &f);
        assert_eq!(ratios.price_to_earnings_ratio, None);
        assert_eq!(ratios.price_to_book_ratio, None);
        assert_eq!(ratios.price_to_sales_ratio, None);
        assert_eq!(ratios.book_value_per_share, None);
        assert_eq!(ratios.revenue_per_share, None);
        approx(ratios.net_profit_margin, 0.25);
        approx(ratios.current_ratio, 2.0);
        approx(ratios.dividend_yield, 0.005);

        let metrics = key_metrics_from_facts("TSM", &f);
        approx(metrics.market_cap, 200e9);
        assert_eq!(metrics.enterprise_value, None);
        assert_eq!(metrics.ev_to_ebitda, None);
        assert_eq!(metrics.earnings_yield, None);
        assert_eq!(metrics.graham_number, None);
        approx(metrics.return_on_equity, 25.0 / 150.0);
    }

    #[test]
    fn division_by_zero_is_none_not_infinity() {
        assert_eq!(div(Some(1.0), Some(0.0)), None);
        assert_eq!(div(None, Some(1.0)), None);
        assert_eq!(div(Some(1.0), None), None);
    }

    #[test]
    fn average_needs_both_balances() {
        assert_eq!(average(Some(10.0), Some(20.0)), Some(15.0));
        assert_eq!(average(Some(10.0), None), None);
        assert_eq!(average(None, None), None);
    }

    #[test]
    fn a_prior_balance_outside_a_year_back_is_not_used() {
        let trailing = statement(&[(TOTAL_REVENUE, &[("2026-09-30", 100.0)])]);
        let balance = statement(&[(
            TOTAL_ASSETS,
            &[
                ("2023-09-30", 1.0),
                ("2025-12-31", 2.0),
                ("2026-03-31", 3.0),
                ("2026-06-30", 4.0),
                ("2026-09-30", 5.0),
            ],
        )]);
        let f = facts_from(&QuoteSummaryResponse::default(), &trailing, &balance);
        assert_eq!(f.total_assets, Some(5.0));
        assert_eq!(f.prior_total_assets, None);
        assert_eq!(ratios_from_facts("X", &f).asset_turnover, None);
    }

    #[test]
    fn averaged_ratios_are_none_without_the_year_ago_balance() {
        let f = Facts {
            prior_receivables: None,
            prior_inventory: None,
            prior_payables: None,
            prior_total_assets: None,
            ..fixture_facts()
        };
        let metrics = key_metrics_from_facts("X", &f);
        assert_eq!(metrics.days_of_sales_outstanding, None);
        assert_eq!(metrics.cash_conversion_cycle, None);
        let ratios = ratios_from_facts("X", &f);
        assert_eq!(ratios.receivables_turnover, None);
        assert_eq!(ratios.inventory_turnover, None);
        assert_eq!(ratios.asset_turnover, None);
    }
}

//! Fundamental data endpoints: company overview, financials, earnings, dividends, splits, calendars.

use finance_query_base::error::{FinanceError, Result};
use finance_query_base::init;
use finance_query_base::support::common::dates::parse_date;
use std::collections::HashMap;

use super::api::EarningsHorizon;
use super::build_client;
use super::models::*;

pub mod etf;

/// Fetch company overview and fundamentals.
pub async fn company_overview(symbol: &str) -> Result<CompanyOverviewDTO> {
    let client = build_client()?;
    let json = client.get("OVERVIEW", &[("symbol", symbol)]).await?;

    let obj = json.as_object().ok_or_else(|| {
        FinanceError::response_structure("overview", "Expected object in OVERVIEW response")
    })?;

    fn str_val(obj: &serde_json::Map<String, serde_json::Value>, key: &str) -> Option<String> {
        let v = obj.get(key)?.as_str()?;
        if v == "None" || v == "-" || v.is_empty() {
            None
        } else {
            Some(v.to_string())
        }
    }

    fn f64_val(obj: &serde_json::Map<String, serde_json::Value>, key: &str) -> Option<f64> {
        obj.get(key)?.as_str()?.parse().ok()
    }

    fn u32_val(obj: &serde_json::Map<String, serde_json::Value>, key: &str) -> Option<u32> {
        obj.get(key)?.as_str()?.parse().ok()
    }

    Ok(CompanyOverviewDTO {
        symbol: str_val(obj, "Symbol").unwrap_or_else(|| symbol.to_string()),
        asset_type: str_val(obj, "AssetType"),
        name: str_val(obj, "Name"),
        description: str_val(obj, "Description"),
        exchange: str_val(obj, "Exchange"),
        currency: str_val(obj, "Currency"),
        country: str_val(obj, "Country"),
        sector: str_val(obj, "Sector"),
        industry: str_val(obj, "Industry"),
        market_capitalization: f64_val(obj, "MarketCapitalization"),
        pe_ratio: f64_val(obj, "PERatio"),
        peg_ratio: f64_val(obj, "PEGRatio"),
        book_value: f64_val(obj, "BookValue"),
        dividend_per_share: f64_val(obj, "DividendPerShare"),
        dividend_yield: f64_val(obj, "DividendYield"),
        eps: f64_val(obj, "EPS"),
        revenue_per_share_ttm: f64_val(obj, "RevenuePerShareTTM"),
        profit_margin: f64_val(obj, "ProfitMargin"),
        operating_margin_ttm: f64_val(obj, "OperatingMarginTTM"),
        return_on_assets_ttm: f64_val(obj, "ReturnOnAssetsTTM"),
        return_on_equity_ttm: f64_val(obj, "ReturnOnEquityTTM"),
        revenue_ttm: f64_val(obj, "RevenueTTM"),
        gross_profit_ttm: f64_val(obj, "GrossProfitTTM"),
        ebitda: f64_val(obj, "EBITDA"),
        week_52_high: f64_val(obj, "52WeekHigh"),
        week_52_low: f64_val(obj, "52WeekLow"),
        moving_average_50day: f64_val(obj, "50DayMovingAverage"),
        moving_average_200day: f64_val(obj, "200DayMovingAverage"),
        shares_outstanding: f64_val(obj, "SharesOutstanding"),
        beta: f64_val(obj, "Beta"),
        forward_pe: f64_val(obj, "ForwardPE"),
        price_to_sales_ratio_ttm: f64_val(obj, "PriceToSalesRatioTTM"),
        price_to_book_ratio: f64_val(obj, "PriceToBookRatio"),
        analyst_target_price: f64_val(obj, "AnalystTargetPrice"),
        analyst_rating_strong_buy: u32_val(obj, "AnalystRatingStrongBuy"),
        analyst_rating_buy: u32_val(obj, "AnalystRatingBuy"),
        analyst_rating_hold: u32_val(obj, "AnalystRatingHold"),
        analyst_rating_sell: u32_val(obj, "AnalystRatingSell"),
        analyst_rating_strong_sell: u32_val(obj, "AnalystRatingStrongSell"),
    })
}

/// Fetch a canonical [`CompanyProfile`] for a symbol.
pub(crate) async fn fetch_company_profile_response(
    symbol: &str,
) -> Result<finance_query_base::models::fundamentals::CompanyProfile> {
    let dto = company_overview(symbol).await?;
    Ok(init!(
        finance_query_base::models::fundamentals::CompanyProfile {
            symbol: Some(dto.symbol),
            name: dto.name,
            description: dto.description,
            asset_type: dto.asset_type,
            exchange: dto.exchange,
            currency: dto.currency,
            country: dto.country,
            sector: dto.sector,
            industry: dto.industry,
            market_cap: dto.market_capitalization,
            isin: None,
            cusip: None,
            active: None,
            is_etf: None,
            is_adr: None,
            is_fund: None,
            cik: None,
            ipo_date: None,
            provider_id: Some(finance_query_base::Provider::AlphaVantage),
        }
    ))
}

/// Fetch ETF profile and top holdings.
pub async fn etf_profile(symbol: &str) -> Result<EtfProfileDTO> {
    let client = build_client()?;
    let json = client.get("ETF_PROFILE", &[("symbol", symbol)]).await?;
    Ok(parse_etf_profile(&json, symbol))
}

fn parse_etf_profile(json: &serde_json::Value, symbol: &str) -> EtfProfileDTO {
    fn str_val(v: &serde_json::Value, key: &str) -> Option<String> {
        let s = v.get(key)?.as_str()?;
        if s == "None" || s.is_empty() {
            None
        } else {
            Some(s.to_string())
        }
    }

    fn f64_val(v: &serde_json::Value, key: &str) -> Option<f64> {
        v.get(key)?.as_str()?.parse().ok()
    }

    let holdings = json
        .get("holdings")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .map(|h| EtfHoldingDTO {
                    symbol: h.get("symbol").and_then(|v| v.as_str()).map(String::from),
                    description: h
                        .get("description")
                        .and_then(|v| v.as_str())
                        .map(String::from),
                    weight: h.get("weight").and_then(|v| v.as_str()?.parse().ok()),
                })
                .collect()
        })
        .unwrap_or_default();
    let sectors = json
        .get("sectors")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .map(|s| EtfSectorDTO {
                    sector: str_val(s, "sector"),
                    weight: f64_val(s, "weight"),
                })
                .collect()
        })
        .unwrap_or_default();

    EtfProfileDTO {
        symbol: str_val(json, "symbol").unwrap_or_else(|| symbol.to_string()),
        name: str_val(json, "name"),
        asset_type: str_val(json, "asset_type"),
        net_assets: f64_val(json, "net_assets"),
        net_expense_ratio: f64_val(json, "net_expense_ratio"),
        portfolio_turnover: f64_val(json, "portfolio_turnover"),
        dividend_yield: f64_val(json, "dividend_yield"),
        inception_date: str_val(json, "inception_date"),
        holdings,
        sectors,
    }
}

/// Fetch income statement (annual and quarterly).
pub async fn income_statement(symbol: &str) -> Result<FinancialStatementsDTO> {
    fetch_financial_statement(symbol, "INCOME_STATEMENT").await
}

/// Fetch balance sheet (annual and quarterly).
pub async fn balance_sheet(symbol: &str) -> Result<FinancialStatementsDTO> {
    fetch_financial_statement(symbol, "BALANCE_SHEET").await
}

/// Fetch cash flow statement (annual and quarterly).
pub async fn cash_flow(symbol: &str) -> Result<FinancialStatementsDTO> {
    fetch_financial_statement(symbol, "CASH_FLOW").await
}

async fn fetch_financial_statement(symbol: &str, function: &str) -> Result<FinancialStatementsDTO> {
    let client = build_client()?;
    let json = client.get(function, &[("symbol", symbol)]).await?;

    fn parse_reports(json: &serde_json::Value, key: &str) -> Vec<FinancialReportDTO> {
        json.get(key)
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|r| {
                        let obj = r.as_object()?;
                        let fiscal_date = obj.get("fiscalDateEnding")?.as_str()?.to_string();
                        let currency = obj
                            .get("reportedCurrency")
                            .and_then(|v| v.as_str())
                            .unwrap_or("USD")
                            .to_string();
                        let mut fields = std::collections::HashMap::new();
                        for (k, v) in obj {
                            if k != "fiscalDateEnding" && k != "reportedCurrency" {
                                fields.insert(k.clone(), v.clone());
                            }
                        }
                        Some(FinancialReportDTO {
                            fiscal_date_ending: fiscal_date,
                            reported_currency: currency,
                            fields,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    Ok(FinancialStatementsDTO {
        symbol: json
            .get("symbol")
            .and_then(|v| v.as_str())
            .unwrap_or(symbol)
            .to_string(),
        annual_reports: parse_reports(&json, "annualReports"),
        quarterly_reports: parse_reports(&json, "quarterlyReports"),
    })
}

/// Fetch earnings history (annual and quarterly EPS data).
pub async fn earnings(symbol: &str) -> Result<EarningsHistoryDTO> {
    let client = build_client()?;
    let json = client.get("EARNINGS", &[("symbol", symbol)]).await?;

    fn parse_earnings(json: &serde_json::Value, key: &str) -> Vec<EarningsDataDTO> {
        json.get(key)
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .map(|e| EarningsDataDTO {
                        fiscal_date_ending: e
                            .get("fiscalDateEnding")
                            .and_then(|v| v.as_str())
                            .map(String::from),
                        reported_date: e
                            .get("reportedDate")
                            .and_then(|v| v.as_str())
                            .map(String::from),
                        reported_eps: e.get("reportedEPS").and_then(|v| v.as_str()?.parse().ok()),
                        estimated_eps: e.get("estimatedEPS").and_then(|v| v.as_str()?.parse().ok()),
                        surprise: e.get("surprise").and_then(|v| v.as_str()?.parse().ok()),
                        surprise_percentage: e
                            .get("surprisePercentage")
                            .and_then(|v| v.as_str()?.parse().ok()),
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    Ok(EarningsHistoryDTO {
        symbol: json
            .get("symbol")
            .and_then(|v| v.as_str())
            .unwrap_or(symbol)
            .to_string(),
        annual_earnings: parse_earnings(&json, "annualEarnings"),
        quarterly_earnings: parse_earnings(&json, "quarterlyEarnings"),
    })
}

/// Fetch canonical quarterly earnings-surprise history for a symbol.
pub(crate) async fn fetch_earnings_surprises_response(
    symbol: &str,
) -> Result<Vec<finance_query_base::models::fundamentals::EarningsSurprise>> {
    let history = earnings(symbol).await?;
    Ok(history
        .quarterly_earnings
        .into_iter()
        .map(|e| {
            init!(finance_query_base::models::fundamentals::EarningsSurprise {
                symbol: Some(history.symbol.clone()),
                period_end: e.fiscal_date_ending.as_deref().and_then(parse_date),
                report_date: e.reported_date.as_deref().and_then(parse_date),
                actual_eps: e.reported_eps,
                estimated_eps: e.estimated_eps,
                surprise: e.surprise,
                surprise_percent: e.surprise_percentage,
            })
        })
        .collect())
}

/// Fetch historical dividend events.
pub async fn dividends(symbol: &str) -> Result<Vec<DividendEventDTO>> {
    let client = build_client()?;
    let json = client.get("DIVIDENDS", &[("symbol", symbol)]).await?;
    parse_dividends(&json)
}

fn event_rows(json: &serde_json::Value) -> Result<&Vec<serde_json::Value>> {
    json.get("data").and_then(|v| v.as_array()).ok_or_else(|| {
        FinanceError::response_structure("data", "Missing data array in corporate events response")
    })
}

fn event_str(row: &serde_json::Value, key: &str) -> Option<String> {
    let s = row.get(key)?.as_str()?;
    if s == "None" || s.is_empty() {
        None
    } else {
        Some(s.to_string())
    }
}

fn parse_dividends(json: &serde_json::Value) -> Result<Vec<DividendEventDTO>> {
    Ok(event_rows(json)?
        .iter()
        .map(|row| DividendEventDTO {
            ex_dividend_date: event_str(row, "ex_dividend_date"),
            declaration_date: event_str(row, "declaration_date"),
            record_date: event_str(row, "record_date"),
            payment_date: event_str(row, "payment_date"),
            amount: event_str(row, "amount").and_then(|s| s.parse().ok()),
        })
        .collect())
}

/// Fetch historical stock split events.
pub async fn splits(symbol: &str) -> Result<Vec<SplitEventDTO>> {
    let client = build_client()?;
    let json = client.get("SPLITS", &[("symbol", symbol)]).await?;
    parse_splits(&json)
}

fn parse_splits(json: &serde_json::Value) -> Result<Vec<SplitEventDTO>> {
    Ok(event_rows(json)?
        .iter()
        .map(|row| SplitEventDTO {
            effective_date: event_str(row, "effective_date"),
            split_factor: event_str(row, "split_factor").and_then(|s| s.parse().ok()),
        })
        .collect())
}

/// A CSV field, with the empty and `null` placeholders Alpha Vantage writes for missing values as `None`.
fn csv_cell(cols: &[String], index: usize) -> Option<String> {
    cols.get(index)
        .filter(|s| !s.is_empty() && *s != "null")
        .cloned()
}

fn csv_rows(csv: &str) -> impl Iterator<Item = Vec<String>> {
    csv.lines().skip(1).map(split_csv_line)
}

/// Splits on commas outside double quotes; `""` inside a quoted field is a literal quote.
fn split_csv_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                field.push('"');
            }
            '"' => quoted = !quoted,
            ',' if !quoted => fields.push(std::mem::take(&mut field)),
            _ => field.push(c),
        }
    }
    fields.push(field);
    fields
}

/// Fetch listing status (active or delisted).
///
/// * `status` - `"active"` (default) or `"delisted"`
pub async fn listing_status(status: Option<&str>) -> Result<Vec<ListingEntryDTO>> {
    let client = build_client()?;
    let params: Vec<(&str, &str)> = match status {
        Some(s) => vec![("state", s)],
        None => vec![],
    };
    let csv = client
        .get_csv(
            "LISTING_STATUS",
            &params,
            "symbol,name,exchange,assetType,ipoDate,delistingDate,status",
        )
        .await?;

    Ok(csv_rows(&csv)
        .map(|cols| ListingEntryDTO {
            symbol: cols[0].to_string(),
            name: csv_cell(&cols, 1),
            exchange: csv_cell(&cols, 2),
            asset_type: csv_cell(&cols, 3),
            ipo_date: csv_cell(&cols, 4),
            delisting_date: csv_cell(&cols, 5),
            status: csv_cell(&cols, 6),
        })
        .collect())
}

/// Fetch upcoming earnings calendar.
pub async fn earnings_calendar(horizon: EarningsHorizon) -> Result<Vec<EarningsCalendarEntryDTO>> {
    let client = build_client()?;
    let csv = client
        .get_csv(
            "EARNINGS_CALENDAR",
            &[("horizon", horizon.as_param())],
            "symbol,name,reportDate,fiscalDateEnding,estimate,currency",
        )
        .await?;
    Ok(parse_earnings_calendar(&csv))
}

fn parse_earnings_calendar(csv: &str) -> Vec<EarningsCalendarEntryDTO> {
    csv_rows(csv)
        .map(|cols| EarningsCalendarEntryDTO {
            symbol: cols[0].to_string(),
            name: csv_cell(&cols, 1),
            report_date: csv_cell(&cols, 2),
            fiscal_date_ending: csv_cell(&cols, 3),
            estimate: csv_cell(&cols, 4).and_then(|s| s.parse().ok()),
            currency: csv_cell(&cols, 5),
        })
        .collect()
}

/// Fetch upcoming IPO calendar.
pub async fn ipo_calendar() -> Result<Vec<IpoCalendarEntryDTO>> {
    let client = build_client()?;
    let csv = client
        .get_csv(
            "IPO_CALENDAR",
            &[],
            "symbol,name,ipoDate,priceRangeLow,priceRangeHigh,currency,exchange",
        )
        .await?;
    Ok(parse_ipo_calendar(&csv))
}

/// Columns: `symbol,name,ipoDate,priceRangeLow,priceRangeHigh,currency,exchange`.
fn parse_ipo_calendar(csv: &str) -> Vec<IpoCalendarEntryDTO> {
    csv_rows(csv)
        .map(|cols| IpoCalendarEntryDTO {
            symbol: csv_cell(&cols, 0),
            name: csv_cell(&cols, 1),
            ipo_date: csv_cell(&cols, 2),
            price_range: price_range(csv_cell(&cols, 3), csv_cell(&cols, 4)),
            exchange: csv_cell(&cols, 6),
        })
        .collect()
}

/// `low-high`, or one price when both match; a range of zeros means none is set yet.
fn price_range(low: Option<String>, high: Option<String>) -> Option<String> {
    let priced = |s: Option<String>| s.filter(|v| v.parse::<f64>().is_ok_and(|p| p > 0.0));
    match (priced(low), priced(high)) {
        (Some(low), Some(high)) if low == high => Some(low),
        (Some(low), Some(high)) => Some(format!("{low}-{high}")),
        (low, high) => low.or(high),
    }
}

// ============================================================================
// Canonical model conversion functions
// ============================================================================

/// Fetch canonical FinancialStatement for a symbol.
pub async fn fetch_financials_response(
    symbol: &str,
    stmt_type: finance_query_base::StatementType,
    frequency: finance_query_base::Frequency,
) -> Result<finance_query_base::models::fundamentals::FinancialStatement> {
    let stmts = match stmt_type {
        finance_query_base::StatementType::Income => income_statement(symbol).await?,
        finance_query_base::StatementType::Balance => balance_sheet(symbol).await?,
        finance_query_base::StatementType::CashFlow => cash_flow(symbol).await?,
        _ => {
            return Err(FinanceError::invalid_parameter(
                "stmt_type",
                format!("{stmt_type:?} is not supported by Alpha Vantage"),
            ));
        }
    };

    let reports = match frequency {
        finance_query_base::Frequency::Annual => &stmts.annual_reports,
        finance_query_base::Frequency::Quarterly => &stmts.quarterly_reports,
        _ => {
            return Err(FinanceError::invalid_parameter(
                "frequency",
                format!("{frequency:?} is not supported by Alpha Vantage"),
            ));
        }
    };

    let data = pivot_av_reports(reports);

    Ok(finance_query_base::providers::build_financial_statement(
        symbol.to_string(),
        stmt_type,
        frequency,
        finance_query_base::Provider::AlphaVantage,
        data,
    ))
}

/// Pivot Alpha Vantage FinancialReportDTO entries into the canonical
/// `HashMap<String, HashMap<String, serde_json::Value>>` format. Values stay as sent
/// (numbers arrive as strings, missing ones as `"None"`); the statement builder parses them.
fn pivot_av_reports(
    reports: &[FinancialReportDTO],
) -> HashMap<String, HashMap<String, serde_json::Value>> {
    let mut data: HashMap<String, HashMap<String, serde_json::Value>> = HashMap::new();

    for report in reports {
        let date = &report.fiscal_date_ending;
        for (key, value) in &report.fields {
            data.entry(key.clone())
                .or_default()
                .insert(date.clone(), value.clone());
        }
    }

    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn etf_profile_keeps_the_sector_breakdown() {
        let json = serde_json::json!({
            "net_assets": "400000000000",
            "sectors": [
                {"sector": "INFORMATION TECHNOLOGY", "weight": "0.516"},
                {"sector": "COMMUNICATION SERVICES", "weight": "0.158"}
            ],
            "holdings": []
        });
        let profile = super::etf::to_etf_profile(parse_etf_profile(&json, "QQQ"));
        assert_eq!(profile.sector_weightings.len(), 2);
        assert_eq!(
            profile.sector_weightings[0].sector.as_deref(),
            Some("INFORMATION TECHNOLOGY")
        );
        assert_eq!(profile.sector_weightings[0].weight, Some(0.516));
    }

    async fn mock_json(server: &mut mockito::Server, function: &str, body: &str) -> mockito::Mock {
        server
            .mock("GET", "/")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("function".into(), function.into()),
                mockito::Matcher::UrlEncoded("symbol".into(), "IBM".into()),
            ]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(body)
            .create_async()
            .await
    }

    #[tokio::test]
    async fn dividends_parse_the_json_data_array() {
        let mut server = mockito::Server::new_async().await;
        let _mock = mock_json(
            &mut server,
            "DIVIDENDS",
            r#"{
                "symbol": "IBM",
                "data": [
                    {
                        "ex_dividend_date": "2026-11-10",
                        "declaration_date": "2026-10-21",
                        "record_date": "2026-11-10",
                        "payment_date": "2026-12-10",
                        "amount": "1.69"
                    },
                    {
                        "ex_dividend_date": "1999-02-08",
                        "declaration_date": "None",
                        "record_date": "None",
                        "payment_date": "None",
                        "amount": "0.22"
                    }
                ]
            }"#,
        )
        .await;

        let client = super::super::build_test_client(&server.url()).unwrap();
        let json = client.get("DIVIDENDS", &[("symbol", "IBM")]).await.unwrap();
        let events = parse_dividends(&json).unwrap();

        assert_eq!(events.len(), 2);
        assert_eq!(events[0].ex_dividend_date.as_deref(), Some("2026-11-10"));
        assert_eq!(events[0].payment_date.as_deref(), Some("2026-12-10"));
        assert_eq!(events[0].amount, Some(1.69));
        assert_eq!(events[1].declaration_date, None);
        assert_eq!(events[1].amount, Some(0.22));
    }

    #[tokio::test]
    async fn splits_parse_the_json_data_array() {
        let mut server = mockito::Server::new_async().await;
        let _mock = mock_json(
            &mut server,
            "SPLITS",
            r#"{
                "symbol": "IBM",
                "data": [
                    {"effective_date": "2021-11-04", "split_factor": "1.0460"},
                    {"effective_date": "1999-05-27", "split_factor": "2.0000"}
                ]
            }"#,
        )
        .await;

        let client = super::super::build_test_client(&server.url()).unwrap();
        let json = client.get("SPLITS", &[("symbol", "IBM")]).await.unwrap();
        let events = parse_splits(&json).unwrap();

        assert_eq!(events.len(), 2);
        assert_eq!(events[0].effective_date.as_deref(), Some("2021-11-04"));
        assert_eq!(events[0].split_factor, Some(1.046));
        assert_eq!(events[1].split_factor, Some(2.0));
    }

    #[test]
    fn an_empty_data_array_is_no_events() {
        let json = serde_json::json!({"symbol": "XYZ", "data": []});
        assert!(parse_dividends(&json).unwrap().is_empty());
        assert!(parse_splits(&json).unwrap().is_empty());
    }

    #[test]
    fn a_response_without_data_is_an_error() {
        let err = parse_dividends(&serde_json::json!({})).unwrap_err();
        assert!(matches!(err, FinanceError::ResponseStructure { .. }));
    }

    #[tokio::test]
    async fn test_company_overview_mock() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("function".into(), "OVERVIEW".into()),
                mockito::Matcher::UrlEncoded("symbol".into(), "AAPL".into()),
            ]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "Symbol": "AAPL",
                    "AssetType": "Common Stock",
                    "Name": "Apple Inc",
                    "Exchange": "NASDAQ",
                    "Currency": "USD",
                    "Country": "USA",
                    "Sector": "TECHNOLOGY",
                    "Industry": "ELECTRONIC COMPUTERS",
                    "MarketCapitalization": "2850000000000",
                    "PERatio": "28.5",
                    "EPS": "6.43",
                    "DividendYield": "0.0055",
                    "52WeekHigh": "199.62",
                    "52WeekLow": "164.08",
                    "SharesOutstanding": "15460000000",
                    "Beta": "1.24"
                })
                .to_string(),
            )
            .create_async()
            .await;

        let client = super::super::build_test_client(&server.url()).unwrap();
        let json = client.get("OVERVIEW", &[("symbol", "AAPL")]).await.unwrap();

        let obj = json.as_object().unwrap();
        assert_eq!(obj.get("Symbol").unwrap().as_str().unwrap(), "AAPL");
        assert_eq!(obj.get("Name").unwrap().as_str().unwrap(), "Apple Inc");
    }

    #[test]
    fn ipo_calendar_reads_each_column_and_drops_zero_price_ranges() {
        let csv = "symbol,name,ipoDate,priceRangeLow,priceRangeHigh,currency,exchange\n\
                   TACK,Amplify ETF Trust,2026-12-14,0,0,USD,NYSE\n\
                   NEWC,New Co,2026-12-21,15.00,17.00,USD,NASDAQ\n";
        let entries = parse_ipo_calendar(csv);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].symbol.as_deref(), Some("TACK"));
        assert_eq!(entries[0].price_range, None);
        assert_eq!(entries[0].exchange.as_deref(), Some("NYSE"));
        assert_eq!(entries[1].price_range.as_deref(), Some("15.00-17.00"));
        assert_eq!(entries[1].exchange.as_deref(), Some("NASDAQ"));
    }

    #[test]
    fn quoted_fields_keep_their_commas() {
        let csv = "symbol,name,exchange,assetType,ipoDate,delistingDate,status\n\
                   BXP,\"BXP, Inc.\",NYSE,Stock,1997-06-18,null,Active\n\
                   Q,\"Say \"\"hi\"\", Co\",NYSE,Stock,,null,Active\n";
        let rows: Vec<Vec<String>> = csv_rows(csv).collect();
        assert_eq!(rows[0].len(), 7);
        assert_eq!(rows[0][1], "BXP, Inc.");
        assert_eq!(csv_cell(&rows[0], 2).as_deref(), Some("NYSE"));
        assert_eq!(csv_cell(&rows[0], 5), None);
        assert_eq!(rows[1][1], "Say \"hi\", Co");
        assert_eq!(rows[1].len(), 7);
    }

    #[test]
    fn earnings_calendar_empty_cells_are_none() {
        let csv = "symbol,name,reportDate,fiscalDateEnding,estimate,currency,timeOfTheDay\n\
                   ABVX,ABIVAX SA,2026-12-14,2026-09-30,-1.27,USD,post-market\n\
                   AIV,APARTMENT INVESTMENT AND MANAGEMENT COMPANY,2026-12-14,2026-09-30,,USD,\n";
        let entries = parse_earnings_calendar(csv);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].estimate, Some(-1.27));
        assert_eq!(entries[1].estimate, None);
        assert_eq!(entries[1].currency.as_deref(), Some("USD"));
    }

    #[test]
    fn statement_values_sent_as_strings_are_parsed() {
        let report: FinancialReportDTO = serde_json::from_value(serde_json::json!({
            "fiscal_date_ending": "2024-09-30",
            "reported_currency": "USD",
            "totalRevenue": "391035000000",
            "grossProfit": "180683000000",
            "researchAndDevelopment": "None"
        }))
        .unwrap();

        let statement = finance_query_base::providers::build_financial_statement(
            "AAPL".into(),
            finance_query_base::StatementType::Income,
            finance_query_base::Frequency::Annual,
            finance_query_base::Provider::AlphaVantage,
            pivot_av_reports(&[report]),
        );

        assert_eq!(
            statement.statement["total_revenue"]
                [&chrono::NaiveDate::from_ymd_opt(2024, 9, 30).unwrap()],
            391035e6
        );
        assert_eq!(
            statement.statement["gross_profit"]
                [&chrono::NaiveDate::from_ymd_opt(2024, 9, 30).unwrap()],
            180683e6
        );
        assert!(!statement.statement.contains_key("research_and_development"));
    }
}

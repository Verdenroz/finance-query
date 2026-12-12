use super::top_holdings_wire::TopHoldingsDTO;
use crate::adapters::yahoo::client::YahooClient;
use crate::adapters::yahoo::endpoints::api;
use finance_query_base::error::{FinanceError, Result};
/// Quote summary endpoint
///
/// Fetches full quote summary data for a single symbol.
/// Uses the /v10/finance/quoteSummary endpoint with all available modules.
use finance_query_base::init;
use finance_query_base::models::fundamentals::SummaryDetail;
use finance_query_base::models::quote::price::Price;
use finance_query_base::models::quote::{
    DefaultKeyStatistics, EarningsHistory, EquityPerformance, FundOwnership, FundPerformance,
    InstitutionOwnership, MajorHoldersBreakdown, NetSharePurchaseActivity, QuoteSummaryResponse,
    TopHoldings,
};
use finance_query_base::providers::Provider;
use serde_json::Value;
use tracing::info;

/// Fetch full quote summary for a symbol
///
/// # Arguments
///
/// * `client` - The Yahoo Finance client
/// * `symbol` - Stock symbol (e.g., "AAPL")
pub(crate) async fn fetch_summary(
    client: &YahooClient,
    symbol: &str,
) -> Result<QuoteSummaryResponse> {
    info!(target: log_target!(), "Fetching quote summary for: {}", symbol);

    let base_url = api::quote_summary(symbol);
    let modules = finance_query_base::models::quote::Module::all()
        .iter()
        .map(|m| m.as_str())
        .collect::<Vec<_>>()
        .join(",");
    let url = format!("{base_url}?modules={modules}");
    let resp = client
        .request_with_crumb(&url)
        .await
        .map_err(|e| e.with_symbol(symbol))?;
    let json: serde_json::Value = resp.json().await?;
    parse_summary(json, symbol)
}

/// Creates a [`QuoteSummaryResponse`] from raw JSON
///
/// # Arguments
///
/// * `json` - The raw JSON response from Yahoo Finance
/// * `symbol` - The stock symbol this response is for
///
/// # Errors
///
/// Returns an error if:
/// - The response structure is invalid
/// - The symbol is not found in the response
/// - Required fields are missing
pub(crate) fn parse_summary(json: Value, symbol: &str) -> Result<QuoteSummaryResponse> {
    // Yahoo Finance response structure:
    // {
    //   "quoteSummary": {
    //     "result": [
    //       {
    //         "price": { ... },
    //         "summaryDetail": { ... },
    //         ...
    //       }
    //     ],
    //     "error": null
    //   }
    // }

    let quote_summary =
        json.get("quoteSummary")
            .ok_or_else(|| FinanceError::ResponseStructure {
                field: "quoteSummary".to_string(),
                context: "Missing quoteSummary field".to_string(),
            })?;

    // Check for errors
    if let Some(error) = quote_summary.get("error")
        && !error.is_null()
    {
        return Err(FinanceError::Provider {
            provider: Provider::Yahoo,
            context: error.to_string(),
        });
    }

    let result = quote_summary
        .get("result")
        .and_then(|r| r.as_array())
        .ok_or_else(|| FinanceError::ResponseStructure {
            field: "result".to_string(),
            context: "Missing or invalid result field".to_string(),
        })?;

    if result.is_empty() {
        return Err(FinanceError::SymbolNotFound {
            symbol: Some(symbol.to_string()),
            context: "No quote summary data found".to_string(),
        });
    }

    let data = &result[0];

    // Helper macro to deserialize a module, returning None on missing/error
    macro_rules! deserialize_module {
        ($name:expr) => {
            data.get($name).and_then(|v| {
                serde::Deserialize::deserialize(v)
                    .inspect_err(|e| {
                        tracing::warn!(target: log_target!(), symbol, module = $name, error = %e, "quoteSummary module failed to parse");
                    })
                    .ok()
            })
        };
    }

    let price: Option<Price> = deserialize_module!("price");
    let top_holdings: Option<TopHoldingsDTO> = deserialize_module!("topHoldings");

    Ok(init!(QuoteSummaryResponse {
        symbol: symbol.to_string(),
        price: price.map(Price::with_percent_changes).map(Box::new),
        summary_detail: deserialize_module!("summaryDetail")
            .map(SummaryDetail::with_fraction_units)
            .map(Box::new),
        financial_data: deserialize_module!("financialData"),
        default_key_statistics: deserialize_module!("defaultKeyStatistics")
            .map(DefaultKeyStatistics::with_percent_units)
            .map(Box::new),
        asset_profile: deserialize_module!("assetProfile"),
        calendar_events: deserialize_module!("calendarEvents"),
        earnings: deserialize_module!("earnings"),
        earnings_trend: deserialize_module!("earningsTrend"),
        earnings_history: deserialize_module!("earningsHistory")
            .map(EarningsHistory::with_percent_units)
            .map(Box::new),
        recommendation_trend: deserialize_module!("recommendationTrend"),
        insider_holders: deserialize_module!("insiderHolders"),
        insider_transactions: deserialize_module!("insiderTransactions"),
        institution_ownership: deserialize_module!("institutionOwnership")
            .map(InstitutionOwnership::with_percent_units)
            .map(Box::new),
        fund_ownership: deserialize_module!("fundOwnership")
            .map(FundOwnership::with_percent_units)
            .map(Box::new),
        major_holders_breakdown: deserialize_module!("majorHoldersBreakdown")
            .map(MajorHoldersBreakdown::with_percent_units)
            .map(Box::new),
        net_share_purchase_activity: deserialize_module!("netSharePurchaseActivity")
            .map(NetSharePurchaseActivity::with_percent_units)
            .map(Box::new),
        quote_type: deserialize_module!("quoteType"),
        summary_profile: deserialize_module!("summaryProfile"),
        sec_filings: deserialize_module!("secFilings"),
        upgrade_downgrade_history: deserialize_module!("upgradeDowngradeHistory"),
        fund_performance: deserialize_module!("fundPerformance")
            .map(FundPerformance::with_percent_units)
            .map(Box::new),
        fund_profile: deserialize_module!("fundProfile"),
        top_holdings: top_holdings
            .map(TopHoldings::from)
            .map(TopHoldings::with_percent_units)
            .map(Box::new),
        index_trend: deserialize_module!("indexTrend"),
        industry_trend: deserialize_module!("industryTrend"),
        sector_trend: deserialize_module!("sectorTrend"),
        equity_performance: deserialize_module!("equityPerformance")
            .map(EquityPerformance::with_percent_units)
            .map(Box::new),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_parse_summary_valid() {
        let json = json!({
            "quoteSummary": {
                "result": [
                    {
                        "price": {
                            "regularMarketPrice": {
                                "raw": 150.0,
                                "fmt": "150.00"
                            }
                        },
                        "summaryDetail": {
                            "previousClose": {
                                "raw": 149.0,
                                "fmt": "149.00"
                            }
                        }
                    }
                ],
                "error": null
            }
        });

        let response = parse_summary(json, "AAPL").unwrap();
        assert!(response.price.is_some());
        assert!(response.summary_detail.is_some());
    }

    #[test]
    fn parse_summary_converts_fraction_percents_to_percent_points() {
        let json = json!({
            "quoteSummary": {
                "result": [{
                    "defaultKeyStatistics": {
                        "52WeekChange": {"raw": 0.1738, "fmt": "17.38%"},
                        "SandP52WeekChange": {"raw": 0.1135, "fmt": "11.35%"},
                        "heldPercentInsiders": {"raw": 0.02, "fmt": "2.00%"},
                        "shortPercentOfFloat": {"raw": 0.0325, "fmt": "3.25%"}
                    },
                    "earningsHistory": {
                        "history": [{"surprisePercent": {"raw": 0.0634, "fmt": "6.34%"}}]
                    },
                    "institutionOwnership": {
                        "ownershipList": [{
                            "pctHeld": {"raw": 0.0779, "fmt": "7.79%"},
                            "pctChange": {"raw": -0.015, "fmt": "-1.50%"}
                        }]
                    },
                    "majorHoldersBreakdown": {
                        "institutionsPercentHeld": {"raw": 0.6, "fmt": "60.00%"}
                    },
                    "topHoldings": {
                        "holdings": [{"symbol": "MSFT", "holdingPercent": {"raw": 0.081}}]
                    }
                }],
                "error": null
            }
        });

        let response = parse_summary(json, "AAPL").unwrap();
        let raw = |v: &Option<finance_query_base::models::quote::FormattedValue<f64>>| {
            v.as_ref().and_then(|v| v.raw).unwrap()
        };
        let stats = response.default_key_statistics.unwrap();
        assert!((raw(&stats.fifty_two_week_change_percent) - 17.38).abs() < 1e-9);
        assert!((raw(&stats.sp500_fifty_two_week_change_percent) - 11.35).abs() < 1e-9);
        assert!((raw(&stats.held_percent_insiders) - 2.0).abs() < 1e-9);
        assert!((raw(&stats.short_percent_of_float) - 3.25).abs() < 1e-9);
        let history = response.earnings_history.unwrap().history;
        assert!((raw(&history[0].surprise_percent) - 6.34).abs() < 1e-9);
        let owner = &response.institution_ownership.unwrap().ownership_list[0];
        assert!((raw(&owner.held_percent) - 7.79).abs() < 1e-9);
        assert!((raw(&owner.change_percent) + 1.5).abs() < 1e-9);
        let breakdown = response.major_holders_breakdown.unwrap();
        assert!((raw(&breakdown.institutions_percent_held) - 60.0).abs() < 1e-9);
        let holdings = response.top_holdings.unwrap().holdings.unwrap();
        assert!((raw(&holdings[0].holding_percent) - 8.1).abs() < 1e-9);
    }

    #[test]
    fn parse_summary_converts_five_year_avg_dividend_yield_to_a_fraction() {
        let json = json!({
            "quoteSummary": {
                "result": [{
                    "summaryDetail": {
                        "dividendYield": {"raw": 0.003, "fmt": "0.30%"},
                        "fiveYearAvgDividendYield": {"raw": 0.46, "fmt": "0.46"}
                    }
                }],
                "error": null
            }
        });

        let detail = parse_summary(json, "AAPL").unwrap().summary_detail.unwrap();
        let raw = |v: &Option<finance_query_base::models::quote::FormattedValue<f64>>| {
            v.as_ref().and_then(|v| v.raw).unwrap()
        };
        assert!((raw(&detail.dividend_yield) - 0.003).abs() < 1e-9);
        assert!((raw(&detail.five_year_avg_dividend_yield) - 0.0046).abs() < 1e-9);
        let five_year = detail.five_year_avg_dividend_yield.unwrap();
        assert_eq!(five_year.fmt.as_deref(), Some("0.46%"));
    }

    #[test]
    fn test_parse_summary_error() {
        let json = json!({
            "quoteSummary": {
                "result": [],
                "error": null
            }
        });

        let err = parse_summary(json, "INVALID").unwrap_err();
        assert!(matches!(
            err,
            FinanceError::SymbolNotFound { symbol: Some(ref s), .. } if s == "INVALID"
        ));
    }

    #[test]
    fn test_parse_summary_malformed_module_is_none() {
        let json = json!({
            "quoteSummary": {
                "result": [
                    {
                        "price": { "regularMarketPrice": { "raw": 150.0, "fmt": "150.00" } },
                        "financialData": "not an object"
                    }
                ],
                "error": null
            }
        });

        let response = parse_summary(json, "AAPL").unwrap();
        assert!(response.price.is_some());
        assert!(response.financial_data.is_none());
    }

    #[test]
    fn summary_and_batch_quotes_agree_on_change_percent() {
        use crate::adapters::yahoo::quote::quotes::parse_quotes_batch;
        use finance_query_base::models::quote::Quote;

        let summary_json: Value = serde_json::from_str(include_str!(
            "../../../../../../tests/fixtures/yahoo/quote_summary_price.json"
        ))
        .unwrap();
        let summary = parse_summary(summary_json, "AAPL").unwrap();
        let from_summary = Quote::from_response(&summary, None, None);

        let batch = parse_quotes_batch(include_bytes!(
            "../../../../../../tests/fixtures/yahoo/batch_quote.json"
        ))
        .unwrap();
        let from_batch = Quote::from_response(&batch[0].1, None, None);

        let raw = |v: &Option<finance_query_base::models::quote::FormattedValue<f64>>| {
            v.as_ref().and_then(|v| v.raw).unwrap()
        };
        assert!(
            (raw(&from_summary.regular_market_change_percent)
                - raw(&from_batch.regular_market_change_percent))
            .abs()
                < 1e-6
        );
        assert!(
            (raw(&from_summary.post_market_change_percent)
                - raw(&from_batch.post_market_change_percent))
            .abs()
                < 1e-6
        );
        assert_eq!(
            from_summary
                .regular_market_change_percent
                .and_then(|v| v.fmt)
                .as_deref(),
            Some("0.39%")
        );
    }
}

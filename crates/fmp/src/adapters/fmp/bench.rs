//! FMP parsers exposed to `benches/` through `__bench`.

use finance_query_base::models::quote::Quote;

/// Parse an FMP quote body and convert it to a [`Quote`].
pub fn parse_fmp_quote(body: &[u8]) -> finance_query_base::Result<Quote> {
    let quotes: Vec<crate::adapters::fmp::FmpQuoteDTO> = serde_json::from_slice(body)?;
    let quote = crate::adapters::fmp::first_quote(quotes, "AAPL")?;
    let response = crate::adapters::fmp::quote::prices::quote_to_canonical("AAPL", quote);
    Ok(Quote::from_response(&response, None, None))
}

/// Parse an FMP daily historical-price body into candles.
pub fn parse_fmp_daily_chart(
    body: &[u8],
) -> finance_query_base::Result<Vec<finance_query_base::Candle>> {
    Ok(crate::adapters::fmp::quote::prices::historical_to_candles(
        serde_json::from_slice(body)?,
    ))
}

/// Parse an FMP intraday-price body into candles.
pub fn parse_fmp_intraday_chart(
    body: &[u8],
) -> finance_query_base::Result<Vec<finance_query_base::Candle>> {
    Ok(crate::adapters::fmp::quote::prices::intraday_to_candles(
        serde_json::from_slice(body)?,
    ))
}

/// Parse an FMP income-statement body into a [`FinancialStatement`](finance_query_base::FinancialStatement).
pub fn parse_fmp_income(
    body: &[u8],
) -> finance_query_base::Result<finance_query_base::FinancialStatement> {
    let rows: Vec<crate::adapters::fmp::fundamentals::IncomeStatementDTO> =
        serde_json::from_slice(body)?;
    Ok(finance_query_base::providers::build_financial_statement(
        "AAPL".to_string(),
        finance_query_base::StatementType::Income,
        finance_query_base::Frequency::Annual,
        finance_query_base::Provider::Fmp,
        crate::adapters::fmp::fundamentals::pivot_financials(rows),
    ))
}

/// Canonicalize an FMP cash-flow statement's metric map.
pub fn canonicalize_fmp_cashflow(
    metrics: &std::collections::BTreeMap<
        String,
        std::collections::BTreeMap<chrono::NaiveDate, f64>,
    >,
) -> std::collections::BTreeMap<String, std::collections::BTreeMap<chrono::NaiveDate, f64>> {
    finance_query_base::providers::statement_metrics::canonicalize(
        finance_query_base::Provider::Fmp,
        finance_query_base::StatementType::CashFlow,
        metrics.clone(),
    )
}

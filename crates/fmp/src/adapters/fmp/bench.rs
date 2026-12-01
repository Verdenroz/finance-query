//! FMP parsers exposed to `benches/` through `__bench`.

use crate::models::quote::Quote;

/// Parse an FMP quote body and convert it to a [`Quote`].
pub fn parse_fmp_quote(body: &[u8]) -> crate::Result<Quote> {
    let quotes: Vec<crate::adapters::fmp::FmpQuoteDTO> = serde_json::from_slice(body)?;
    let response = crate::adapters::fmp::quote::prices::quote_to_canonical("AAPL", &quotes);
    Ok(Quote::from_response(&response, None, None))
}

/// Parse an FMP daily historical-price body into candles.
pub fn parse_fmp_daily_chart(body: &[u8]) -> crate::Result<Vec<crate::Candle>> {
    Ok(crate::adapters::fmp::quote::prices::historical_to_candles(
        serde_json::from_slice(body)?,
    ))
}

/// Parse an FMP intraday-price body into candles.
pub fn parse_fmp_intraday_chart(body: &[u8]) -> crate::Result<Vec<crate::Candle>> {
    Ok(crate::adapters::fmp::quote::prices::intraday_to_candles(
        serde_json::from_slice(body)?,
    ))
}

/// Parse an FMP income-statement body into a [`FinancialStatement`](crate::FinancialStatement).
pub fn parse_fmp_income(body: &[u8]) -> crate::Result<crate::FinancialStatement> {
    let rows: Vec<crate::adapters::fmp::fundamentals::IncomeStatementDTO> =
        serde_json::from_slice(body)?;
    Ok(crate::providers::build_financial_statement(
        "AAPL".to_string(),
        crate::StatementType::Income,
        crate::Frequency::Annual,
        crate::Provider::Fmp,
        crate::adapters::fmp::fundamentals::pivot_financials(rows),
    ))
}

/// Canonicalize an FMP cash-flow statement's metric map.
pub fn canonicalize_fmp_cashflow(
    metrics: &std::collections::BTreeMap<String, std::collections::BTreeMap<String, f64>>,
) -> std::collections::BTreeMap<String, std::collections::BTreeMap<String, f64>> {
    crate::providers::statement_metrics::canonicalize(
        crate::Provider::Fmp,
        crate::StatementType::CashFlow,
        metrics.clone(),
    )
}

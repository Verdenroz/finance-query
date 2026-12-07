//! Massive parsers exposed to `benches/` through `__bench`.

use crate::models::quote::Quote;

/// Parse a Massive single-ticker snapshot body and convert it to a [`Quote`].
pub fn parse_polygon_quote(body: &[u8]) -> crate::Result<Quote> {
    let snapshot: crate::adapters::massive::models::SingleSnapshotResponseDTO =
        serde_json::from_slice(body)?;
    let response =
        crate::adapters::massive::snapshot_to_canonical("AAPL", snapshot.ticker.as_ref());
    Ok(Quote::from_response(&response, None, None))
}

/// Parse a Massive aggregates body into [`StockBar`](crate::StockBar)s.
pub fn parse_polygon_bars(body: &[u8]) -> crate::Result<Vec<crate::StockBar>> {
    let response: crate::adapters::massive::models::AggregateResponseDTO =
        serde_json::from_slice(body)?;
    response
        .results
        .unwrap_or_default()
        .into_iter()
        .map(crate::adapters::massive::chart::bars::bar_to_canonical)
        .collect()
}

/// Parse a Massive income-statements body into a [`FinancialStatement`](crate::FinancialStatement).
pub fn parse_polygon_income(body: &[u8]) -> crate::Result<crate::FinancialStatement> {
    let response: crate::adapters::massive::models::PaginatedResponseDTO<
        crate::adapters::massive::IncomeStatementDTO,
    > = serde_json::from_slice(body)?;
    Ok(crate::providers::build_financial_statement(
        "AAPL".to_string(),
        crate::StatementType::Income,
        crate::Frequency::Quarterly,
        crate::Provider::Massive,
        crate::adapters::massive::pivot_statements(response.results.unwrap_or_default()),
    ))
}

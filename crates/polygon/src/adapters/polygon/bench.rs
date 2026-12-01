//! Polygon parsers exposed to `benches/` through `__bench`.

use crate::models::quote::Quote;

/// Parse a Polygon single-ticker snapshot body and convert it to a [`Quote`].
pub fn parse_polygon_quote(body: &[u8]) -> crate::Result<Quote> {
    let snapshot: crate::adapters::polygon::models::SingleSnapshotResponseDTO =
        serde_json::from_slice(body)?;
    let response =
        crate::adapters::polygon::snapshot_to_canonical("AAPL", snapshot.ticker.as_ref());
    Ok(Quote::from_response(&response, None, None))
}

/// Parse a Polygon aggregates body into [`StockBar`](crate::StockBar)s.
pub fn parse_polygon_bars(body: &[u8]) -> crate::Result<Vec<crate::StockBar>> {
    let response: crate::adapters::polygon::models::AggregateResponseDTO =
        serde_json::from_slice(body)?;
    response
        .results
        .unwrap_or_default()
        .into_iter()
        .map(crate::adapters::polygon::chart::bars::bar_to_canonical)
        .collect()
}

/// Parse a Polygon income-statements body into a [`FinancialStatement`](crate::FinancialStatement).
pub fn parse_polygon_income(body: &[u8]) -> crate::Result<crate::FinancialStatement> {
    let response: crate::adapters::polygon::models::PaginatedResponseDTO<
        crate::adapters::polygon::IncomeStatementDTO,
    > = serde_json::from_slice(body)?;
    Ok(crate::providers::build_financial_statement(
        "AAPL".to_string(),
        crate::StatementType::Income,
        crate::Frequency::Quarterly,
        crate::Provider::Polygon,
        crate::adapters::polygon::pivot_statements(response.results.unwrap_or_default()),
    ))
}

/// Common utilities for endpoint modules
///
/// This module provides shared functionality used across different endpoint implementations.
use finance_query_base::error::Result;

/// Helper to validate symbols are non-empty
pub fn validate_symbols(symbols: &[&str]) -> Result<()> {
    if symbols.is_empty() {
        return Err(finance_query_base::error::FinanceError::invalid_parameter(
            "symbols",
            "No symbols provided",
        ));
    }
    Ok(())
}

/// Trim a single symbol, rejecting one that is empty or a bare dot segment
pub fn validate_symbol(symbol: &str) -> Result<&str> {
    let symbol = symbol.trim();
    if symbol.is_empty() {
        return Err(finance_query_base::error::FinanceError::invalid_parameter(
            "symbol",
            "Empty symbol provided",
        ));
    }
    if matches!(symbol, "." | "..") {
        return Err(finance_query_base::error::FinanceError::invalid_parameter(
            "symbol",
            format!("`{symbol}` is not a symbol"),
        ));
    }
    Ok(symbol)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_symbol_valid() {
        assert!(validate_symbol("AAPL").is_ok());
        assert!(validate_symbol("GOOGL").is_ok());
    }

    #[test]
    fn validate_symbol_trims_whitespace() {
        assert_eq!(validate_symbol(" MSFT \n").unwrap(), "MSFT");
    }

    #[test]
    fn validate_symbol_rejects_dot_segments() {
        assert!(validate_symbol(".").is_err());
        assert!(validate_symbol(" .. ").is_err());
        assert_eq!(validate_symbol("7203.T").unwrap(), "7203.T");
    }

    #[test]
    fn test_validate_symbol_empty() {
        assert!(validate_symbol("").is_err());
        assert!(validate_symbol("   ").is_err()); // only whitespace
    }

    #[test]
    fn test_validate_symbols_valid() {
        assert!(validate_symbols(&["AAPL"]).is_ok());
        assert!(validate_symbols(&["AAPL", "GOOGL", "MSFT"]).is_ok());
    }

    #[test]
    fn test_validate_symbols_empty() {
        assert!(validate_symbols(&[]).is_err());
    }
}

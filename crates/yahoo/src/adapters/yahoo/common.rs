/// Common utilities for endpoint modules
///
/// This module provides shared functionality used across different endpoint implementations.
use finance_query_base::error::Result;
use std::borrow::Cow;

/// Reject an empty symbol list and spell each symbol as Yahoo does
/// ([`yahoo_symbol`]).
pub fn validate_symbols<'a>(symbols: &[&'a str]) -> Result<Vec<Cow<'a, str>>> {
    if symbols.is_empty() {
        return Err(finance_query_base::error::FinanceError::invalid_parameter(
            "symbols",
            "No symbols provided",
        ));
    }
    Ok(symbols.iter().map(|symbol| yahoo_symbol(symbol)).collect())
}

/// Yahoo's spelling of `symbol`: a preferred share written `TpC` is `T-PC`
/// there, as Yahoo reads `TpC` as `TPC`. Any other symbol is unchanged.
pub fn yahoo_symbol(symbol: &str) -> Cow<'_, str> {
    match finance_query_types::preferred_share(symbol) {
        Some((root, series)) => Cow::Owned(format!("{root}-P{series}")),
        None => Cow::Borrowed(symbol),
    }
}

/// The entry of `requested` a Yahoo `echo` answers: `echo` itself, else the
/// first entry whose [`yahoo_symbol`] is `echo`.
pub fn requested_spelling<'a>(requested: &[&'a str], echo: &str) -> Option<&'a str> {
    requested
        .iter()
        .find(|symbol| **symbol == echo)
        .or_else(|| requested.iter().find(|symbol| yahoo_symbol(symbol) == echo))
        .copied()
}

/// `echo`, or the caller's `requested` spelling when `echo` is its Yahoo
/// spelling ([`requested_spelling`]).
pub fn label_for(requested: &str, echo: &str) -> String {
    requested_spelling(&[requested], echo)
        .unwrap_or(echo)
        .to_string()
}

/// Trim a single symbol, rejecting one that is empty or a bare dot segment,
/// and spell it as Yahoo does ([`yahoo_symbol`])
pub fn validate_symbol(symbol: &str) -> Result<Cow<'_, str>> {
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
    Ok(yahoo_symbol(symbol))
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
    fn validate_symbol_spells_a_preferred_share_as_yahoo_does() {
        for (symbol, yahoo) in [
            ("TpC", "T-PC"),
            ("ABRpD", "ABR-PD"),
            ("ABRp", "ABR-P"),
            ("AApL", "AA-PL"),
            ("TPC", "TPC"),
            ("aapl", "aapl"),
            ("T-PC", "T-PC"),
            ("BRK.B", "BRK.B"),
            ("EURUSD=X", "EURUSD=X"),
        ] {
            assert_eq!(validate_symbol(symbol).unwrap(), yahoo, "{symbol}");
        }
        assert_eq!(validate_symbols(&["TpC", "TPC"]).unwrap(), ["T-PC", "TPC"]);
    }

    #[test]
    fn an_echo_answers_its_exact_spelling_first() {
        let requested = ["TpC", "TPC", "T-PC"];
        assert_eq!(requested_spelling(&requested, "TPC"), Some("TPC"));
        assert_eq!(requested_spelling(&requested, "T-PC"), Some("T-PC"));
        assert_eq!(requested_spelling(&["TpC", "TPC"], "T-PC"), Some("TpC"));
        assert_eq!(requested_spelling(&["AApL"], "AAPL"), None);
        assert_eq!(label_for("TpC", "T-PC"), "TpC");
        assert_eq!(label_for("aapl", "AAPL"), "AAPL");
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

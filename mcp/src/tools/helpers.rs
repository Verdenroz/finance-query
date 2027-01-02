use finance_query::{Frequency, Interval, StatementType, TimeRange};
use finance_query_server::graphql::literals;
use finance_query_server::limits;
use rmcp::ErrorData as McpError;

use crate::error::{invalid_params, unmapped_variant};

/// Parse a raw interval string such as `1d`.
pub fn parse_interval(s: &str) -> Result<Interval, McpError> {
    s.parse::<Interval>()
        .map_err(|e| invalid_params(format!("{e} (e.g. 1m, 1h, 1d)")))
}

/// Parse a raw range string such as `1mo`.
pub fn parse_range(s: &str) -> Result<TimeRange, McpError> {
    s.parse()
        .map_err(|_| invalid_params(format!("Invalid range '{s}' (e.g. 1d, 1mo, 1y, max)")))
}

pub fn parse_statement_type(s: &str) -> Option<StatementType> {
    s.parse().ok()
}

/// Fallible on purpose: silently defaulting an unrecognized frequency to
/// `Annual` would mask typos, so invalid input must be rejected by the caller.
pub fn parse_frequency(s: &str) -> Option<Frequency> {
    s.parse().ok()
}

pub fn statement_to_gql(statement: StatementType) -> Result<&'static str, McpError> {
    literals::statement_type(statement).map_err(unmapped_variant)
}

pub fn frequency_to_gql(frequency: Frequency) -> Result<&'static str, McpError> {
    literals::frequency(frequency).map_err(unmapped_variant)
}

/// Map an interval to its GraphQL enum literal.
pub fn interval_to_gql(interval: Interval) -> Result<&'static str, McpError> {
    literals::interval(interval).map_err(unmapped_variant)
}

/// Map a time range to its GraphQL enum literal.
pub fn range_to_gql(range: TimeRange) -> Result<&'static str, McpError> {
    literals::time_range(range).map_err(unmapped_variant)
}

/// Split a comma-separated symbols param into a trimmed, non-empty list of
/// at most [`limits::MAX_BATCH`] symbols.
pub fn split_symbols(symbols: &str) -> Result<Vec<String>, McpError> {
    let symbols: Vec<String> = finance_query_server::graphql::fields::split_symbol_list(symbols)
        .into_iter()
        .map(str::to_string)
        .collect();
    if symbols.is_empty() {
        return Err(invalid_params(limits::NO_SYMBOLS));
    }
    if symbols.len() > limits::MAX_BATCH {
        return Err(invalid_params(limits::batch_too_large()));
    }
    Ok(symbols)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_symbols_trims_and_filters_empty_entries() {
        assert_eq!(split_symbols("AAPL").unwrap(), vec!["AAPL".to_string()]);
        assert_eq!(
            split_symbols("AAPL, MSFT ,GOOG").unwrap(),
            vec!["AAPL".to_string(), "MSFT".to_string(), "GOOG".to_string()]
        );
        assert_eq!(
            split_symbols("AAPL,,MSFT,").unwrap(),
            vec!["AAPL".to_string(), "MSFT".to_string()]
        );
    }

    #[test]
    fn split_symbols_refuses_blank_input() {
        for blank in ["", "   ", ",", " , "] {
            let err = split_symbols(blank).unwrap_err();
            assert_eq!(
                err.code,
                rmcp::model::ErrorCode::INVALID_PARAMS,
                "{blank:?}"
            );
            assert!(err.message.contains(limits::NO_SYMBOLS), "{blank:?}");
        }
    }

    #[test]
    fn unparseable_intervals_and_ranges_are_invalid_params() {
        assert_eq!(parse_interval("1h").unwrap(), Interval::OneHour);
        assert_eq!(parse_range("1y").unwrap(), TimeRange::OneYear);
        for err in [
            parse_interval("2y").unwrap_err(),
            parse_range("forever").unwrap_err(),
        ] {
            assert_eq!(err.code, rmcp::model::ErrorCode::INVALID_PARAMS);
        }
    }

    #[test]
    fn ambiguous_interval_names_both_spellings() {
        let err = parse_interval("1M").unwrap_err();
        assert_eq!(err.code, rmcp::model::ErrorCode::INVALID_PARAMS);
        assert!(err.message.contains("\"1mo\""), "{}", err.message);
    }

    #[test]
    fn split_symbols_rejects_more_than_the_batch_limit() {
        let at_limit = vec!["A"; limits::MAX_BATCH].join(",");
        assert_eq!(split_symbols(&at_limit).unwrap().len(), limits::MAX_BATCH);
        let over = format!("{at_limit},B");
        let err = split_symbols(&over).unwrap_err();
        assert_eq!(err.code, rmcp::model::ErrorCode::INVALID_PARAMS);
        assert!(err.message.contains(&limits::MAX_BATCH.to_string()));
    }
}

use finance_query::{Frequency, Interval, StatementType, TimeRange};
use finance_query_server::graphql::literals;
use rmcp::ErrorData as McpError;

use crate::error::unmapped_variant;

/// Parse a raw interval string, falling back to `1d` for unknown input.
pub fn parse_interval(s: &str) -> Interval {
    s.parse().unwrap_or(Interval::OneDay)
}

/// Parse a raw range string, falling back to `1mo` for unknown input.
pub fn parse_range(s: &str) -> TimeRange {
    s.parse().unwrap_or(TimeRange::OneMonth)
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

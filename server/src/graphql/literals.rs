//! GraphQL enum literals for the library's `#[non_exhaustive]` enums, shared
//! by the REST handlers and the MCP tools that build query strings.

use std::fmt;

use finance_query::{Frequency, IndicesRegion, Interval, StatementType, TimeRange, ValueFormat};

/// A library enum variant with no GraphQL literal, raised when the library
/// gains a variant the server has not mapped yet.
#[derive(Debug)]
pub struct UnmappedVariant(String);

impl fmt::Display for UnmappedVariant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} has no GraphQL mapping", self.0)
    }
}

impl std::error::Error for UnmappedVariant {}

fn unmapped(ty: &str, variant: &impl fmt::Debug) -> UnmappedVariant {
    UnmappedVariant(format!("{ty} variant {variant:?}"))
}

/// `GqlValueFormat` literal for a [`ValueFormat`].
pub fn value_format(format: ValueFormat) -> Result<&'static str, UnmappedVariant> {
    match format {
        ValueFormat::Raw => Ok("RAW"),
        ValueFormat::Pretty => Ok("PRETTY"),
        ValueFormat::Both => Ok("BOTH"),
        other => Err(unmapped("ValueFormat", &other)),
    }
}

/// `GqlInterval` literal for an [`Interval`].
pub fn interval(interval: Interval) -> Result<&'static str, UnmappedVariant> {
    match interval {
        Interval::OneMinute => Ok("ONE_MINUTE"),
        Interval::TwoMinutes => Ok("TWO_MINUTES"),
        Interval::FiveMinutes => Ok("FIVE_MINUTES"),
        Interval::FifteenMinutes => Ok("FIFTEEN_MINUTES"),
        Interval::ThirtyMinutes => Ok("THIRTY_MINUTES"),
        Interval::OneHour => Ok("ONE_HOUR"),
        Interval::NinetyMinutes => Ok("NINETY_MINUTES"),
        Interval::OneDay => Ok("ONE_DAY"),
        Interval::FiveDays => Ok("FIVE_DAYS"),
        Interval::OneWeek => Ok("ONE_WEEK"),
        Interval::OneMonth => Ok("ONE_MONTH"),
        Interval::ThreeMonths => Ok("THREE_MONTHS"),
        other => Err(unmapped("Interval", &other)),
    }
}

/// `GqlTimeRange` literal for a [`TimeRange`].
pub fn time_range(range: TimeRange) -> Result<&'static str, UnmappedVariant> {
    match range {
        TimeRange::OneDay => Ok("ONE_DAY"),
        TimeRange::FiveDays => Ok("FIVE_DAYS"),
        TimeRange::OneMonth => Ok("ONE_MONTH"),
        TimeRange::ThreeMonths => Ok("THREE_MONTHS"),
        TimeRange::SixMonths => Ok("SIX_MONTHS"),
        TimeRange::OneYear => Ok("ONE_YEAR"),
        TimeRange::TwoYears => Ok("TWO_YEARS"),
        TimeRange::FiveYears => Ok("FIVE_YEARS"),
        TimeRange::TenYears => Ok("TEN_YEARS"),
        TimeRange::YearToDate => Ok("YEAR_TO_DATE"),
        TimeRange::Max => Ok("MAX"),
        other => Err(unmapped("TimeRange", &other)),
    }
}

/// `GqlStatementType` literal for a [`StatementType`].
pub fn statement_type(statement: StatementType) -> Result<&'static str, UnmappedVariant> {
    match statement {
        StatementType::Income => Ok("INCOME"),
        StatementType::Balance => Ok("BALANCE"),
        StatementType::CashFlow => Ok("CASH_FLOW"),
        other => Err(unmapped("StatementType", &other)),
    }
}

/// `GqlFrequency` literal for a [`Frequency`].
pub fn frequency(frequency: Frequency) -> Result<&'static str, UnmappedVariant> {
    match frequency {
        Frequency::Annual => Ok("ANNUAL"),
        Frequency::Quarterly => Ok("QUARTERLY"),
        other => Err(unmapped("Frequency", &other)),
    }
}

/// `GqlIndicesRegion` literal for an [`IndicesRegion`].
pub fn indices_region(region: IndicesRegion) -> Result<&'static str, UnmappedVariant> {
    match region {
        IndicesRegion::Americas => Ok("AMERICAS"),
        IndicesRegion::Europe => Ok("EUROPE"),
        IndicesRegion::AsiaPacific => Ok("ASIA_PACIFIC"),
        IndicesRegion::MiddleEastAfrica => Ok("MIDDLE_EAST_AFRICA"),
        IndicesRegion::Currencies => Ok("CURRENCIES"),
        other => Err(unmapped("IndicesRegion", &other)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literals_match_the_graphql_enum_names() {
        assert_eq!(value_format(ValueFormat::Both).unwrap(), "BOTH");
        assert_eq!(interval(Interval::OneDay).unwrap(), "ONE_DAY");
        assert_eq!(interval(Interval::NinetyMinutes).unwrap(), "NINETY_MINUTES");
        assert_eq!(time_range(TimeRange::Max).unwrap(), "MAX");
        assert_eq!(time_range(TimeRange::YearToDate).unwrap(), "YEAR_TO_DATE");
        assert_eq!(
            statement_type(StatementType::CashFlow).unwrap(),
            "CASH_FLOW"
        );
        assert_eq!(frequency(Frequency::Quarterly).unwrap(), "QUARTERLY");
        assert_eq!(
            indices_region(IndicesRegion::AsiaPacific).unwrap(),
            "ASIA_PACIFIC"
        );
    }
}

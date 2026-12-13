//! Period-label resolution shared by the macro-data adapters.
//!
//! BLS and the World Bank spell their period labels differently (`"Q01"`,
//! `"2023Q3"`, `"M04"`), but both resolve to the same thing:
//! [`MacroObservation::date`](crate::models::economic::MacroObservation::date),
//! documented as the **start** of the period. These helpers own
//! that convention so the adapters cannot drift from it.

use chrono::NaiveDate;

/// Start of the `month`th month (1-12) of `year`.
pub fn month_start(year: &str, month: u32) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(year.parse().ok()?, month, 1)
}

/// Start of the `quarter`th quarter (1-4) of `year`.
pub fn quarter_start(year: &str, quarter: u32) -> Option<NaiveDate> {
    month_start(year, (quarter - 1) * 3 + 1)
}

/// January 1 of `year`.
pub fn year_start(year: &str) -> Option<NaiveDate> {
    month_start(year, 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quarters_start_on_the_first_month_of_the_quarter() {
        assert_eq!(
            quarter_start("2026", 1),
            NaiveDate::from_ymd_opt(2026, 1, 1)
        );
        assert_eq!(
            quarter_start("2026", 2),
            NaiveDate::from_ymd_opt(2026, 4, 1)
        );
        assert_eq!(
            quarter_start("2026", 4),
            NaiveDate::from_ymd_opt(2026, 10, 1)
        );
    }

    #[test]
    fn months_and_years_are_zero_padded() {
        assert_eq!(month_start("2026", 4), NaiveDate::from_ymd_opt(2026, 4, 1));
        assert_eq!(
            month_start("2026", 12),
            NaiveDate::from_ymd_opt(2026, 12, 1)
        );
        assert_eq!(year_start("2026"), NaiveDate::from_ymd_opt(2026, 1, 1));
        assert_eq!(year_start("20x6"), None);
    }
}

//! `ECONOMIC` capability for the BLS Public Data API.

use chrono::NaiveDate;
use finance_query_base::error::Result;
use finance_query_base::init;
use finance_query_base::models::economic::{EconomicSeries, MacroObservation, SeriesFrequency};
use finance_query_base::support::common::numbers::parse_number;
use finance_query_base::support::common::periods;

use super::models::BlsSeries;

/// A BLS period label resolved to a date and a reporting frequency.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Period {
    /// Start of the period.
    pub date: NaiveDate,
    pub frequency: SeriesFrequency,
}

/// Resolve a `(year, period)` pair to the start date of that period.
///
/// Returns `None` for BLS's annual-aggregate periods (`M13`, `Q05`, `S03`).
/// Those rows are folded into an otherwise sub-annual series and would collide
/// with a real observation's date, so they are dropped rather than merged.
pub(super) fn resolve_period(year: &str, period: &str) -> Option<Period> {
    let (kind, n) = period.split_at_checked(1)?;
    let n: u32 = n.parse().ok()?;
    match kind {
        "M" if (1..=12).contains(&n) => Some(Period {
            date: periods::month_start(year, n)?,
            frequency: SeriesFrequency::Monthly,
        }),
        "Q" if (1..=4).contains(&n) => Some(Period {
            date: periods::quarter_start(year, n)?,
            frequency: SeriesFrequency::Quarterly,
        }),
        "S" if (1..=2).contains(&n) => Some(Period {
            date: half_start(year, n)?,
            frequency: SeriesFrequency::Semiannual,
        }),
        "A" => Some(Period {
            date: periods::year_start(year)?,
            frequency: SeriesFrequency::Annual,
        }),
        // M13 / Q05 / S03 are annual aggregates, and anything else is a period
        // code this adapter does not know how to date.
        _ => None,
    }
}

fn half_start(year: &str, half: u32) -> Option<NaiveDate> {
    periods::month_start(year, (half - 1) * 6 + 1)
}

/// Parse a BLS value string. `"-"` marks a figure BLS could not publish.
pub(super) fn parse_value(raw: &str) -> Option<f64> {
    parse_number(raw, &["-"])
}

/// Map a BLS series onto the canonical [`EconomicSeries`].
///
/// BLS returns newest-first; the canonical model documents chronological
/// order, so observations are sorted ascending here.
pub(super) fn to_canonical(series_id: &str, series: BlsSeries) -> EconomicSeries {
    let title = series.catalog.and_then(|c| c.series_title);

    let mut frequency: Option<SeriesFrequency> = None;
    let mut observations: Vec<MacroObservation> = series
        .data
        .into_iter()
        .filter_map(|point| {
            let period = resolve_period(&point.year, &point.period)?;
            // The first datable row settles the frequency; BLS never mixes
            // base frequencies within one series id.
            frequency.get_or_insert(period.frequency);
            Some(init!(MacroObservation {
                date: period.date,
                value: parse_value(&point.value),
            }))
        })
        .collect();
    observations.sort_by(|a, b| a.date.cmp(&b.date));

    init!(EconomicSeries {
        series_id: series_id.to_string(),
        title,
        // BLS reports no unit field; the unit is implied by the series id and
        // stated in its title, so claiming one here would be a guess.
        units: None,
        frequency,
        observations,
    })
}

/// Fetch a BLS series as the canonical
/// [`EconomicSeries`](finance_query_base::models::economic::EconomicSeries).
pub(crate) async fn fetch_economic_series_response(series_id: &str) -> Result<EconomicSeries> {
    let series = super::client()?.series(series_id).await?;
    Ok(to_canonical(series_id, series))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_start_in_january_and_july() {
        assert_eq!(half_start("2026", 1), NaiveDate::from_ymd_opt(2026, 1, 1));
        assert_eq!(half_start("2026", 2), NaiveDate::from_ymd_opt(2026, 7, 1));
    }
}

//! `ECONOMIC` capability for World Bank Open Data.

use finance_query_base::NaiveDate;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::init;
use finance_query_base::models::economic::{EconomicSeries, MacroObservation, SeriesFrequency};
use finance_query_base::support::common::periods;

use super::models::WorldBankObservation;

/// Country used when a series id names only an indicator, the World Bank's
/// world aggregate, so a bare `"NY.GDP.MKTP.CD"` is still a valid series.
pub(crate) const DEFAULT_COUNTRY: &str = "WLD";

/// Split a `"<COUNTRY>/<INDICATOR>"` series id into its parts.
///
/// A bare indicator (no `/`) resolves against [`DEFAULT_COUNTRY`].
pub(crate) fn split_series_id(series_id: &str) -> (String, String) {
    match series_id.split_once('/') {
        Some((country, indicator)) if !country.is_empty() && !indicator.is_empty() => {
            (country.trim().to_uppercase(), indicator.trim().to_string())
        }
        _ => (DEFAULT_COUNTRY.to_string(), series_id.trim().to_string()),
    }
}

/// Reject `all` and `;`-joined country lists: the API answers them with every
/// country's rows in one list, which one [`EconomicSeries`] cannot represent.
pub(crate) fn check_single_country(country: &str) -> Result<()> {
    if country == "ALL" || country.contains(';') {
        return Err(FinanceError::invalid_parameter(
            "series_id",
            format!("'{country}' names several countries; request one country or aggregate"),
        ));
    }
    Ok(())
}

/// Normalise a World Bank period label to the start date of that period,
/// which is what [`MacroObservation::date`] documents.
///
/// Accepts `"2023"`, `"2023Q3"`, and `"2023M04"`; `None` for any other label.
pub(crate) fn normalize_date(period: &str) -> Option<NaiveDate> {
    let period = period.trim();
    if let Some((year, quarter)) = period.split_once('Q')
        && let Ok(q) = quarter.parse::<u32>()
        && (1..=4).contains(&q)
    {
        return periods::quarter_start(year, q);
    }
    if let Some((year, month)) = period.split_once('M')
        && let Ok(m) = month.parse::<u32>()
        && (1..=12).contains(&m)
    {
        return periods::month_start(year, m);
    }
    if period.len() == 4 && period.chars().all(|c| c.is_ascii_digit()) {
        return periods::year_start(period);
    }
    None
}

/// Infer the reporting frequency from the shape of a period label.
///
/// One label settles it: the World Bank never mixes base frequencies within
/// a single country/indicator series.
pub(crate) fn infer_frequency(period: Option<&str>) -> Option<SeriesFrequency> {
    let first = period?;
    if first.contains('Q') {
        Some(SeriesFrequency::Quarterly)
    } else if first.contains('M') {
        Some(SeriesFrequency::Monthly)
    } else if first.len() == 4 {
        Some(SeriesFrequency::Annual)
    } else {
        None
    }
}

/// Map raw observations onto the canonical [`EconomicSeries`].
///
/// The API returns newest-first; the canonical model documents chronological
/// order, so observations are reversed here.
pub(crate) fn to_canonical(
    series_id: &str,
    raw: Vec<WorldBankObservation>,
) -> Result<EconomicSeries> {
    let frequency = infer_frequency(raw.first().map(|o| o.date.as_str()));

    let title = raw
        .first()
        .and_then(|o| o.indicator.as_ref())
        .and_then(|i| i.value.clone());
    let country = raw
        .first()
        .and_then(|o| o.country.as_ref())
        .and_then(|c| c.value.clone());
    let units = raw
        .iter()
        .find_map(|o| o.unit.as_ref().filter(|u| !u.trim().is_empty()).cloned());

    let mut observations = raw
        .into_iter()
        .map(|o| {
            let date = normalize_date(&o.date).ok_or_else(|| {
                FinanceError::response_structure(
                    "worldbank.date",
                    format!("unrecognised period label {:?}", o.date),
                )
            })?;
            Ok(init!(MacroObservation {
                date,
                value: o.value,
            }))
        })
        .collect::<Result<Vec<MacroObservation>>>()?;
    observations.reverse();

    Ok(init!(EconomicSeries {
        series_id: series_id.to_string(),
        // The indicator name alone ("GDP (current US$)") doesn't say which
        // country it describes, and the series id may have defaulted to WLD.
        title: match (title, country) {
            (Some(t), Some(c)) => Some(format!("{t} — {c}")),
            (Some(t), None) => Some(t),
            (None, c) => c,
        },
        units,
        frequency,
        observations,
    }))
}

/// Fetch a World Bank indicator series as the canonical
/// [`EconomicSeries`](finance_query_base::models::economic::EconomicSeries).
pub(crate) async fn fetch_economic_series_response(series_id: &str) -> Result<EconomicSeries> {
    let (country, indicator) = split_series_id(series_id);
    check_single_country(&country)?;
    let raw = super::client()?.indicator(&country, &indicator).await?;
    to_canonical(series_id, raw)
}

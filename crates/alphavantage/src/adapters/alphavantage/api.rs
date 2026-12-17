//! Provider-specific Alpha Vantage operations, re-exported as
//! `finance_query::alphavantage::<name>`.

use crate::adapters::alphavantage::fundamentals;
use finance_query_base::error::Result;
use finance_query_base::models::calendar::{EarningsCalendarEntry, IpoCalendarEntry};

/// How far ahead [`earnings_calendar`] looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum EarningsHorizon {
    /// The next three months.
    #[default]
    ThreeMonths,
    /// The next six months.
    SixMonths,
    /// The next twelve months.
    TwelveMonths,
}

impl EarningsHorizon {
    pub(crate) fn as_param(self) -> &'static str {
        match self {
            Self::ThreeMonths => "3month",
            Self::SixMonths => "6month",
            Self::TwelveMonths => "12month",
        }
    }
}

/// Fetch the upcoming earnings calendar over `horizon` (market-wide, not symbol-filtered).
pub async fn earnings_calendar(horizon: EarningsHorizon) -> Result<Vec<EarningsCalendarEntry>> {
    let entries = fundamentals::earnings_calendar(horizon).await?;
    Ok(entries.into_iter().map(Into::into).collect())
}

/// Fetch the upcoming IPO calendar (market-wide, not symbol-filtered).
pub async fn ipo_calendar() -> Result<Vec<IpoCalendarEntry>> {
    let entries = fundamentals::ipo_calendar().await?;
    Ok(entries.into_iter().map(Into::into).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn earnings_calendar_sends_the_horizon() {
        let mut server = mockito::Server::new_async().await;
        let mock = server
            .mock("GET", "/query")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("function".into(), "EARNINGS_CALENDAR".into()),
                mockito::Matcher::UrlEncoded("horizon".into(), "12month".into()),
            ]))
            .with_status(200)
            .with_body(
                "symbol,name,reportDate,fiscalDateEnding,estimate,currency,timeOfTheDay\n\
                 IBM,INTERNATIONAL BUSINESS MACHINES CORP,2027-01-27,2026-12-31,4.64,USD,\n",
            )
            .expect(1)
            .create_async()
            .await;

        let entries = crate::adapters::alphavantage::with_mock_server(
            &server.url(),
            earnings_calendar(EarningsHorizon::TwelveMonths),
        )
        .await
        .unwrap();

        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].symbol, "IBM");
        assert_eq!(
            entries[0].report_date,
            chrono::NaiveDate::from_ymd_opt(2027, 1, 27)
        );
        assert_eq!(entries[0].estimate, Some(4.64));
        mock.assert_async().await;
    }
}

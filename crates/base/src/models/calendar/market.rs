//! Market-wide calendar models.
//!
//! Returned by the [`Capability::CALENDAR`](finance_query_types::Capability::CALENDAR) route
//! via `Providers::calendar`. These span the whole
//! market over a date range, unlike [`CalendarEvent`](crate::CalendarEvent),
//! which builds a per-symbol timeline from already-fetched Yahoo quote data.

use chrono::NaiveDate;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

use crate::models::quote::MarketState;
use crate::models::wire_enum::wire_enum;

wire_enum! {
    /// How a market holiday changes the trading day.
    HolidayStatus, unknown = "UNKNOWN" {
        /// The exchange is closed all day.
        Closed => "CLOSED" / "closed",
        /// The exchange closes early.
        EarlyClose => "EARLY_CLOSE" / "early_close",
    }
}

wire_enum! {
    /// When in the trading day a company releases its earnings.
    EarningsTime, unknown = "unknown" {
        /// Before the market opens.
        BeforeOpen => "bmo" / "before_open",
        /// After the market closes.
        AfterClose => "amc" / "after_close",
        /// During market hours.
        DuringMarket => "dmh" / "during_market",
    }
}

wire_enum! {
    /// Where an initial public offering stands.
    IpoDealStatus, unknown = "unknown" {
        /// Filed with the regulator, not yet scheduled to price.
        Filed => "filed" / "filed",
        /// Scheduled to price.
        Expected => "expected" / "expected",
        /// Priced and listed.
        Priced => "priced" / "priced",
        /// Withdrawn before pricing.
        Withdrawn => "withdrawn" / "withdrawn",
    }
}

/// Which market-wide calendar to fetch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CalendarKind {
    /// Earnings releases.
    Earnings,
    /// Initial public offerings.
    Ipo,
    /// Dividend payments.
    Dividend,
    /// Stock splits.
    Split,
    /// Macro-economic releases.
    Economic,
    /// Market holidays and early closes.
    MarketHoliday,
    /// Live exchange open/closed status: a snapshot, not a dated event, so
    /// it takes no date range.
    MarketStatus,
}

/// One market-wide calendar entry.
///
/// The `kind`-specific payload lives in [`MarketCalendarEntry::detail`].
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct MarketCalendarEntry {
    /// Ticker symbol. `None` for economic releases, which are market-wide.
    pub symbol: Option<String>,
    /// Event date.
    #[serde(default)]
    pub date: Option<NaiveDate>,
    /// Scheduled time of the event, Unix epoch seconds, for providers that
    /// report one (economic releases). FMP's zone-less stamp is read as UTC.
    #[serde(default)]
    pub time: Option<i64>,
    /// Event-specific payload.
    pub detail: CalendarDetail,
}

impl MarketCalendarEntry {
    /// An entry for `symbol` on `date` carrying `detail`, with no time of day.
    ///
    /// Set [`time`](Self::time) with [`init!`](crate::init) on top of this value.
    pub fn new(symbol: Option<String>, date: Option<NaiveDate>, detail: CalendarDetail) -> Self {
        Self {
            symbol,
            date,
            time: None,
            detail,
        }
    }
}

/// The event-specific payload of a [`MarketCalendarEntry`].
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[serde(rename_all_fields = "camelCase")]
#[non_exhaustive]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CalendarDetail {
    /// An earnings release, with actuals once reported.
    ///
    /// Providers report different subsets; anything a provider lacks is `None`.
    #[non_exhaustive]
    Earnings {
        /// Reported EPS, if already released.
        eps: Option<f64>,
        /// Consensus EPS estimate.
        eps_estimated: Option<f64>,
        /// Reported revenue, if already released.
        revenue: Option<f64>,
        /// Consensus revenue estimate.
        revenue_estimated: Option<f64>,
        /// End of the fiscal period being reported (`YYYY-MM-DD`).
        #[serde(default, deserialize_with = "crate::kit::common::dates::lenient_date")]
        fiscal_date_ending: Option<NaiveDate>,
        /// When in the trading day the release happens.
        time: Option<EarningsTime>,
        /// Company name.
        company: Option<String>,
        /// Number of analyst estimates behind the consensus.
        estimate_count: Option<u32>,
        /// Reported EPS against the consensus, in percent, once released.
        surprise_percent: Option<f64>,
        /// EPS reported for the same quarter a year earlier.
        previous_eps: Option<f64>,
        /// Date of the same quarter's release a year earlier (`YYYY-MM-DD`).
        #[serde(default, deserialize_with = "crate::kit::common::dates::lenient_date")]
        previous_report_date: Option<NaiveDate>,
        /// Market capitalisation when the calendar was read.
        market_cap: Option<f64>,
    },
    /// An initial public offering.
    #[non_exhaustive]
    Ipo {
        /// Company name.
        company: Option<String>,
        /// Listing exchange.
        exchange: Option<String>,
        /// Where the offering stands.
        #[serde(rename = "actions")]
        status: Option<IpoDealStatus>,
        /// Shares offered.
        shares: Option<f64>,
        /// Offering price range as reported (e.g. `"17.00-19.00"`).
        price_range: Option<String>,
        /// Market capitalisation at offering.
        market_cap: Option<f64>,
    },
    /// A dividend payment.
    #[non_exhaustive]
    Dividend {
        /// Dividend amount per share.
        dividend: Option<f64>,
        /// Split-adjusted dividend amount per share.
        adj_dividend: Option<f64>,
        /// Record date (`YYYY-MM-DD`).
        #[serde(default, deserialize_with = "crate::kit::common::dates::lenient_date")]
        record_date: Option<NaiveDate>,
        /// Payment date (`YYYY-MM-DD`).
        #[serde(default, deserialize_with = "crate::kit::common::dates::lenient_date")]
        payment_date: Option<NaiveDate>,
        /// Declaration date (`YYYY-MM-DD`).
        #[serde(default, deserialize_with = "crate::kit::common::dates::lenient_date")]
        declaration_date: Option<NaiveDate>,
    },
    /// A stock split.
    #[non_exhaustive]
    Split {
        /// Split ratio numerator (new shares).
        numerator: Option<f64>,
        /// Split ratio denominator (old shares).
        denominator: Option<f64>,
    },
    /// A market holiday or early close, or a live market status snapshot.
    ///
    /// [`CalendarKind::MarketHoliday`] entries set `status`;
    /// [`CalendarKind::MarketStatus`] entries set `market_state`.
    #[non_exhaustive]
    MarketHoliday {
        /// Holiday name (e.g. `"Thanksgiving"`), or the market's name for a status snapshot.
        name: Option<String>,
        /// Exchange the holiday applies to (e.g. `"NYSE"`).
        exchange: Option<String>,
        /// Whether the holiday closes the exchange all day or early.
        status: Option<HolidayStatus>,
        /// The session the market is in now, for a status snapshot.
        market_state: Option<MarketState>,
        /// Session open as `HH:MM` (24-hour) in the exchange's local time zone
        /// (US Eastern for NYSE and Nasdaq), on an early-close day or in a status snapshot.
        open: Option<String>,
        /// Session close as `HH:MM` (24-hour) in the exchange's local time zone,
        /// on an early-close day or in a status snapshot.
        close: Option<String>,
    },
    /// A macro-economic release.
    #[non_exhaustive]
    Economic {
        /// Event name (e.g. `"CPI m/m"`).
        event: Option<String>,
        /// Country code or name.
        country: Option<String>,
        /// Reported value, if already released.
        actual: Option<f64>,
        /// Previous period's value.
        previous: Option<f64>,
        /// Consensus estimate.
        estimate: Option<f64>,
        /// Absolute change from the previous value.
        change: Option<f64>,
        /// Percentage change from the previous value.
        change_percent: Option<f64>,
        /// Provider-assigned impact rating (e.g. `"High"`).
        impact: Option<String>,
    },
}

impl CalendarDetail {
    /// An [`Earnings`](Self::Earnings) payload with every field `None`.
    ///
    /// The variant is `#[non_exhaustive]`, so outside this crate set its fields
    /// with [`init!`](crate::init) on top of this value:
    /// `init!(CalendarDetail::Earnings { eps: Some(1.2), ..CalendarDetail::earnings() })`.
    pub fn earnings() -> Self {
        Self::Earnings {
            eps: None,
            eps_estimated: None,
            revenue: None,
            revenue_estimated: None,
            fiscal_date_ending: None,
            time: None,
            company: None,
            estimate_count: None,
            surprise_percent: None,
            previous_eps: None,
            previous_report_date: None,
            market_cap: None,
        }
    }

    /// An [`Ipo`](Self::Ipo) payload with every field `None`.
    ///
    /// Set fields with [`init!`](crate::init) on top of it, as with [`earnings`](Self::earnings).
    pub fn ipo() -> Self {
        Self::Ipo {
            company: None,
            exchange: None,
            status: None,
            shares: None,
            price_range: None,
            market_cap: None,
        }
    }

    /// A [`Dividend`](Self::Dividend) payload with every field `None`.
    ///
    /// Set fields with [`init!`](crate::init) on top of it, as with [`earnings`](Self::earnings).
    pub fn dividend() -> Self {
        Self::Dividend {
            dividend: None,
            adj_dividend: None,
            record_date: None,
            payment_date: None,
            declaration_date: None,
        }
    }

    /// A [`Split`](Self::Split) payload with every field `None`.
    ///
    /// Set fields with [`init!`](crate::init) on top of it, as with [`earnings`](Self::earnings).
    pub fn split() -> Self {
        Self::Split {
            numerator: None,
            denominator: None,
        }
    }

    /// A [`MarketHoliday`](Self::MarketHoliday) payload with every field `None`.
    ///
    /// Set fields with [`init!`](crate::init) on top of it, as with [`earnings`](Self::earnings).
    pub fn market_holiday() -> Self {
        Self::MarketHoliday {
            name: None,
            exchange: None,
            status: None,
            market_state: None,
            open: None,
            close: None,
        }
    }

    /// An [`Economic`](Self::Economic) payload with every field `None`.
    ///
    /// Set fields with [`init!`](crate::init) on top of it, as with [`earnings`](Self::earnings).
    pub fn economic() -> Self {
        Self::Economic {
            event: None,
            country: None,
            actual: None,
            previous: None,
            estimate: None,
            change: None,
            change_percent: None,
            impact: None,
        }
    }
}

#[cfg(feature = "dataframe")]
impl finance_query_types::FrameEnum for CalendarDetail {
    const VARIANTS: &'static [&'static str] = &[
        "earnings",
        "ipo",
        "dividend",
        "split",
        "market_holiday",
        "economic",
    ];

    fn frame_value(&self) -> &'static str {
        match self {
            Self::Earnings { .. } => "earnings",
            Self::Ipo { .. } => "ipo",
            Self::Dividend { .. } => "dividend",
            Self::Split { .. } => "split",
            Self::MarketHoliday { .. } => "market_holiday",
            Self::Economic { .. } => "economic",
        }
    }
}

#[cfg(feature = "dataframe")]
impl MarketCalendarEntry {
    /// Converts the entries to a polars DataFrame, one row per entry.
    ///
    /// Columns are `symbol` (string), `date` (`Date`), `time` (`Datetime`) and `event_type` (an
    /// enum of the entry kinds), then one nullable column per detail field,
    /// null for the event types without it. Date-like fields are `Date` columns
    /// and an earnings release's `time` is `time_of_day`.
    pub fn vec_to_dataframe(
        entries: &[Self],
    ) -> ::polars::prelude::PolarsResult<::polars::prelude::DataFrame> {
        use polars::prelude::*;

        DataFrame::new(
            entries.len(),
            vec![
                Series::new(
                    "symbol".into(),
                    entries
                        .iter()
                        .map(|e| e.symbol.as_deref())
                        .collect::<Vec<_>>(),
                )
                .into(),
                crate::__dataframe::naive_date(
                    "date".into(),
                    entries.iter().map(|e| e.date.as_ref()),
                ),
                crate::__dataframe::epoch_datetime(
                    "time".into(),
                    crate::__dataframe::EpochUnit::Seconds,
                    false,
                    entries.iter().map(|e| e.time),
                ),
                crate::__dataframe::enum_column(
                    "event_type".into(),
                    entries.iter().map(|e| Some(&e.detail)),
                )?,
                payload_column!(entries, detail, CalendarDetail, eps: f64, Earnings),
                payload_column!(entries, detail, CalendarDetail, eps_estimated: f64, Earnings),
                payload_column!(entries, detail, CalendarDetail, revenue: f64, Earnings),
                payload_column!(entries, detail, CalendarDetail, revenue_estimated: f64, Earnings),
                crate::__dataframe::naive_date(
                    "fiscal_date_ending".into(),
                    entries.iter().map(|e| match &e.detail {
                        CalendarDetail::Earnings {
                            fiscal_date_ending, ..
                        } => fiscal_date_ending.as_ref(),
                        _ => None,
                    }),
                ),
                crate::__dataframe::enum_column(
                    "time_of_day".into(),
                    entries.iter().map(|e| match &e.detail {
                        CalendarDetail::Earnings { time, .. } => time.as_ref(),
                        _ => None,
                    }),
                )?,
                payload_column!(entries, detail, CalendarDetail, company: String, Earnings|Ipo),
                payload_column!(entries, detail, CalendarDetail, estimate_count: u32, Earnings),
                payload_column!(entries, detail, CalendarDetail, surprise_percent: f64, Earnings),
                payload_column!(entries, detail, CalendarDetail, previous_eps: f64, Earnings),
                crate::__dataframe::naive_date(
                    "previous_report_date".into(),
                    entries.iter().map(|e| match &e.detail {
                        CalendarDetail::Earnings {
                            previous_report_date,
                            ..
                        } => previous_report_date.as_ref(),
                        _ => None,
                    }),
                ),
                payload_column!(entries, detail, CalendarDetail, market_cap: f64, Earnings|Ipo),
                payload_column!(entries, detail, CalendarDetail, exchange: String, Ipo|MarketHoliday),
                crate::__dataframe::enum_column(
                    "actions".into(),
                    entries.iter().map(|e| match &e.detail {
                        CalendarDetail::Ipo { status, .. } => status.as_ref(),
                        _ => None,
                    }),
                )?,
                payload_column!(entries, detail, CalendarDetail, shares: f64, Ipo),
                payload_column!(entries, detail, CalendarDetail, price_range: String, Ipo),
                payload_column!(entries, detail, CalendarDetail, dividend: f64, Dividend),
                payload_column!(entries, detail, CalendarDetail, adj_dividend: f64, Dividend),
                crate::__dataframe::naive_date(
                    "record_date".into(),
                    entries.iter().map(|e| match &e.detail {
                        CalendarDetail::Dividend { record_date, .. } => record_date.as_ref(),
                        _ => None,
                    }),
                ),
                crate::__dataframe::naive_date(
                    "payment_date".into(),
                    entries.iter().map(|e| match &e.detail {
                        CalendarDetail::Dividend { payment_date, .. } => payment_date.as_ref(),
                        _ => None,
                    }),
                ),
                crate::__dataframe::naive_date(
                    "declaration_date".into(),
                    entries.iter().map(|e| match &e.detail {
                        CalendarDetail::Dividend {
                            declaration_date, ..
                        } => declaration_date.as_ref(),
                        _ => None,
                    }),
                ),
                payload_column!(entries, detail, CalendarDetail, numerator: f64, Split),
                payload_column!(entries, detail, CalendarDetail, denominator: f64, Split),
                payload_column!(entries, detail, CalendarDetail, name: String, MarketHoliday),
                crate::__dataframe::enum_column(
                    "status".into(),
                    entries.iter().map(|e| match &e.detail {
                        CalendarDetail::MarketHoliday { status, .. } => status.as_ref(),
                        _ => None,
                    }),
                )?,
                crate::__dataframe::enum_column(
                    "market_state".into(),
                    entries.iter().map(|e| match &e.detail {
                        CalendarDetail::MarketHoliday { market_state, .. } => market_state.as_ref(),
                        _ => None,
                    }),
                )?,
                payload_column!(entries, detail, CalendarDetail, open: String, MarketHoliday),
                payload_column!(entries, detail, CalendarDetail, close: String, MarketHoliday),
                payload_column!(entries, detail, CalendarDetail, event: String, Economic),
                payload_column!(entries, detail, CalendarDetail, country: String, Economic),
                payload_column!(entries, detail, CalendarDetail, actual: f64, Economic),
                payload_column!(entries, detail, CalendarDetail, previous: f64, Economic),
                payload_column!(entries, detail, CalendarDetail, estimate: f64, Economic),
                payload_column!(entries, detail, CalendarDetail, change: f64, Economic),
                payload_column!(entries, detail, CalendarDetail, change_percent: f64, Economic),
                payload_column!(entries, detail, CalendarDetail, impact: String, Economic),
            ],
        )
    }

    /// Converts this entry to a one-row polars DataFrame; see [`vec_to_dataframe`](Self::vec_to_dataframe).
    pub fn to_dataframe(&self) -> ::polars::prelude::PolarsResult<::polars::prelude::DataFrame> {
        Self::vec_to_dataframe(std::slice::from_ref(self))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn earnings_json_from_before_the_added_fields_still_deserializes() {
        let entry: MarketCalendarEntry = serde_json::from_value(serde_json::json!({
            "symbol": "AAPL",
            "date": "2026-07-30",
            "detail": {
                "type": "earnings",
                "eps": 1.62,
                "eps_estimated": 1.5,
                "revenue": null,
                "revenue_estimated": null,
                "fiscal_date_ending": "2026-06-30",
                "time": "amc"
            }
        }))
        .unwrap();
        let CalendarDetail::Earnings {
            eps,
            time,
            company,
            market_cap,
            ..
        } = entry.detail
        else {
            panic!("expected Earnings detail");
        };
        assert_eq!((eps, time), (Some(1.62), Some(EarningsTime::AfterClose)));
        assert_eq!((company, market_cap), (None, None));
    }

    #[test]
    fn earnings_time_and_ipo_status_read_provider_spellings() {
        let time = |s: &str| serde_json::from_value::<EarningsTime>(s.into()).unwrap();
        assert_eq!(time("BMO"), EarningsTime::BeforeOpen);
        assert_eq!(time("AMC"), EarningsTime::AfterClose);
        assert_eq!(time("--"), EarningsTime::Unknown);
        assert_eq!(
            serde_json::to_value(EarningsTime::AfterClose).unwrap(),
            "amc"
        );

        let status = |s: &str| serde_json::from_value::<IpoDealStatus>(s.into()).unwrap();
        assert_eq!(status("Expected"), IpoDealStatus::Expected);
        assert_eq!(status("Priced"), IpoDealStatus::Priced);
        assert_eq!(status("postponed"), IpoDealStatus::Unknown);
        assert_eq!(
            serde_json::to_value(IpoDealStatus::Priced).unwrap(),
            "priced"
        );
    }

    #[test]
    fn ipo_status_keeps_the_actions_key() {
        let detail: CalendarDetail =
            serde_json::from_value(serde_json::json!({"type": "ipo", "actions": "priced"}))
                .unwrap();
        assert!(matches!(
            detail,
            CalendarDetail::Ipo {
                status: Some(IpoDealStatus::Priced),
                ..
            }
        ));
        assert_eq!(serde_json::to_value(detail).unwrap()["actions"], "priced");
    }

    #[test]
    fn holiday_status_reads_upstream_spellings_and_writes_the_canonical_one() {
        let read = |s: &str| serde_json::from_value::<HolidayStatus>(s.into()).unwrap();
        assert_eq!(read("closed"), HolidayStatus::Closed);
        assert_eq!(read("early-close"), HolidayStatus::EarlyClose);
        assert_eq!(read("half-day"), HolidayStatus::Unknown);
        assert_eq!(
            serde_json::to_value(HolidayStatus::EarlyClose).unwrap(),
            "EARLY_CLOSE"
        );
    }
}

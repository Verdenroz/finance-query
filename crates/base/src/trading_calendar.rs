//! Bars in a trading year, by asset class.

use crate::Interval;
use crate::models::quote::QuoteType;

/// Trading calendar used to annualise per-bar statistics: different asset
/// classes have different period counts per year.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TradingCalendar {
    /// Exchange-traded (equities, indices): 252 trading days, ~6.5h sessions.
    Exchange,
    /// Futures and commodities: 252 trading days, ~23h electronic sessions.
    Futures,
    /// Foreign exchange: 24h trading, 5 days/week (~260 days/year).
    Forex,
    /// Crypto: continuous 24/7 trading (365 days/year).
    Crypto,
}

impl TradingCalendar {
    /// The calendar an instrument of `instrument_type` trades on: crypto,
    /// currency pairs, futures and commodities have their own, everything else
    /// trades on an exchange.
    pub(crate) fn of(instrument_type: Option<QuoteType>) -> Self {
        match instrument_type {
            Some(QuoteType::Cryptocurrency) => Self::Crypto,
            Some(QuoteType::Currency) => Self::Forex,
            Some(QuoteType::Future | QuoteType::Commodity) => Self::Futures,
            _ => Self::Exchange,
        }
    }

    fn trading_days(self) -> f64 {
        match self {
            TradingCalendar::Exchange | TradingCalendar::Futures => 252.0,
            TradingCalendar::Forex => 260.0,
            TradingCalendar::Crypto => 365.0,
        }
    }

    fn session_secs(self) -> u64 {
        match self {
            TradingCalendar::Exchange => 23_400,
            TradingCalendar::Futures => 82_800,
            TradingCalendar::Forex | TradingCalendar::Crypto => 86_400,
        }
    }
}

/// Number of `interval` periods in a trading year for the given calendar.
/// Week, month and quarter are calendar periods; a five-day bar spans five
/// trading days; intraday counts the bars in one session, a partial last bar
/// included, on every trading day.
pub(crate) fn periods_per_year(interval: Interval, cal: TradingCalendar) -> f64 {
    let days = cal.trading_days();
    match interval {
        Interval::OneDay => days,
        Interval::FiveDays => days / 5.0,
        Interval::OneWeek => 52.0,
        Interval::OneMonth => 12.0,
        Interval::ThreeMonths => 4.0,
        intraday => {
            days * cal
                .session_secs()
                .div_ceil(intraday.duration_secs().unsigned_abs()) as f64
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_exchange_calendar_matches_the_interval_default() {
        for interval in [
            Interval::OneMinute,
            Interval::TwoMinutes,
            Interval::FiveMinutes,
            Interval::FifteenMinutes,
            Interval::ThirtyMinutes,
            Interval::OneHour,
            Interval::NinetyMinutes,
            Interval::OneDay,
            Interval::FiveDays,
            Interval::OneWeek,
            Interval::OneMonth,
            Interval::ThreeMonths,
        ] {
            let periods = periods_per_year(interval, TradingCalendar::Exchange);
            assert!(
                (periods - interval.bars_per_year()).abs() < 1e-9,
                "{interval:?}"
            );
        }
    }

    #[test]
    fn futures_and_commodities_annualise_a_near_round_the_clock_session() {
        let calendar = |t| TradingCalendar::of(Some(t));
        for quote_type in [QuoteType::Future, QuoteType::Commodity] {
            assert_eq!(
                periods_per_year(Interval::OneHour, calendar(quote_type)),
                5_796.0
            );
            assert_eq!(
                periods_per_year(Interval::OneDay, calendar(quote_type)),
                252.0
            );
        }
    }

    #[test]
    fn crypto_and_currency_pairs_trade_their_own_calendars() {
        let daily = |t| periods_per_year(Interval::OneDay, TradingCalendar::of(t));
        assert_eq!(daily(Some(QuoteType::Cryptocurrency)), 365.0);
        assert_eq!(daily(Some(QuoteType::Currency)), 260.0);
        assert_eq!(daily(Some(QuoteType::Equity)), 252.0);
        assert_eq!(daily(None), 252.0);
        assert_eq!(
            periods_per_year(Interval::OneHour, TradingCalendar::Crypto),
            8_760.0
        );
    }

    #[test]
    fn a_partial_last_bar_of_a_session_counts_as_a_whole_bar() {
        let per_year = periods_per_year;
        assert_eq!(
            per_year(Interval::OneHour, TradingCalendar::Exchange),
            1_764.0
        );
        assert_eq!(
            per_year(Interval::NinetyMinutes, TradingCalendar::Exchange),
            1_260.0
        );
        assert_eq!(
            per_year(Interval::NinetyMinutes, TradingCalendar::Futures),
            4_032.0
        );
        assert_eq!(
            per_year(Interval::NinetyMinutes, TradingCalendar::Crypto),
            5_840.0
        );
        assert_eq!(
            per_year(Interval::ThirtyMinutes, TradingCalendar::Exchange),
            3_276.0
        );
    }
}

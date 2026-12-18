//! Internals the `finance-query` provider code reaches into. Not a public API.

pub use crate::config;
pub use crate::kit::{common, keys, singleton};

/// Byte-level scanning helpers of the feed parser.
pub mod feeds {
    pub use crate::feeds::parser::{find, find_byte, trim_ascii, unescape};
}

/// HTML table scraping helpers.
pub mod scrapers {
    pub use crate::scrapers::html;
}

/// Per-handle response caching.
pub mod cache {
    pub use crate::utils::{
        CacheEntry, CacheMode, EVICTION_THRESHOLD, FetchGuards, HasTimestamp, cache_insert,
        eviction_threshold_for, filter_by_range,
    };
}

/// Risk summaries over series stamped in exchange-local time.
#[cfg(feature = "risk")]
pub mod risk {
    pub use crate::risk::align::from_candles_with_offsets;
}

/// Bars in a trading year for an instrument's calendar.
pub mod annualisation {
    use crate::Interval;
    use crate::models::quote::QuoteType;
    use crate::trading_calendar::{TradingCalendar, periods_per_year};

    /// `interval` bars in a year of the calendar `instrument_type` trades on:
    /// 365 days for crypto, 260 for currency pairs, else 252 days of 6.5 hours.
    pub fn bars_per_year(interval: Interval, instrument_type: Option<QuoteType>) -> f64 {
        periods_per_year(interval, TradingCalendar::of(instrument_type))
    }
}

/// Economic-release calendar events.
pub mod calendar {
    pub use crate::models::calendar::release::{build_economic_events, drop_phantom_daily_fills};
}

/// Offline mock providers for handle tests.
#[cfg(any(test, feature = "test-support"))]
pub use crate::providers::mock;

/// Token-bucket rate limiting shared by every adapter.
pub mod rate_limiter {
    pub use crate::rate_limiter::*;
}

/// Streaming machinery shared by the Yahoo, Massive and facade streams.
pub mod streaming {
    /// Provider-neutral stream update types.
    pub mod update {
        pub use crate::streaming::update::*;
    }
    /// The `StreamSource` abstraction and reconnect configuration.
    pub mod source {
        pub use crate::streaming::source::*;
    }
    /// Stream handles and the macros that generate them.
    pub mod handle {
        pub use crate::streaming::handle::*;
    }
    /// Order-book update types.
    #[cfg(feature = "massive")]
    pub mod book {
        pub use crate::streaming::book::*;
    }
    /// Options-chain update types.
    #[cfg(feature = "massive")]
    pub mod options {
        pub use crate::streaming::options::*;
    }
    /// Trade tick types.
    #[cfg(feature = "massive")]
    pub mod trades {
        pub use crate::streaming::trades::*;
    }
}

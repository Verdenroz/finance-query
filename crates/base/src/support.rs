//! Internals the `finance-query` provider code reaches into. Not a public API.

pub use crate::adapters::{common, edgar, keys, singleton, yahoo};
pub use crate::config;

/// HTML table scraping helpers and the Yahoo-adjacent page scrapers.
pub mod scrapers {
    pub use crate::scrapers::{html, stockanalysis, yahoo_exchanges};
}

/// Per-handle response caching.
pub mod cache {
    pub use crate::utils::{
        CacheEntry, CacheMode, EVICTION_THRESHOLD, FetchGuards, HasTimestamp, cache_insert,
        eviction_threshold_for, filter_by_range,
    };
}

/// Economic-release calendar events.
pub mod calendar {
    pub use crate::models::calendar::release::build_economic_events;
}

/// Response builders shared by the provider bridges and the handles.
pub mod providers {
    pub use crate::providers::types::recommendation_from_similar;
}

/// Offline mock providers for handle tests.
#[cfg(any(test, feature = "test-support"))]
pub use crate::providers::mock;

/// Token-bucket rate limiting shared by every adapter.
pub mod rate_limiter {
    pub use crate::rate_limiter::*;
}

/// Streaming machinery the Polygon streams build on.
pub mod streaming {
    /// Provider-neutral stream update types.
    pub mod update {
        pub use crate::streaming::update::*;
    }
    /// The Yahoo stream source.
    pub mod yahoo {
        pub use crate::streaming::yahoo::*;
    }
    /// Stream client types and errors.
    pub mod client {
        pub use crate::streaming::client::*;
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
    #[cfg(feature = "polygon")]
    pub mod book {
        pub use crate::streaming::book::*;
    }
    /// Options-chain update types.
    #[cfg(feature = "polygon")]
    pub mod options {
        pub use crate::streaming::options::*;
    }
    /// Trade tick types.
    #[cfg(feature = "polygon")]
    pub mod trades {
        pub use crate::streaming::trades::*;
    }
}

//! Internals the `finance-query` provider code reaches into. Not a public API.

pub use crate::adapters::{common, keys, singleton, yahoo};
pub use crate::config;

/// HTML table scraping helpers.
pub mod scrapers {
    pub use crate::scrapers::html;
}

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

//! Shared `macro_rules!` scaffolding for the process-global provider
//! singletons (Alpha Vantage, FMP, Massive, FRED).
//!
//! Each of those adapters stores `{api_key, timeout, limiter}` in a
//! `OnceLock` set exactly once (via `init`/`init_with`), and builds a
//! fresh `reqwest`-backed client per call by reading that state back out
//! (`reqwest::Client` is runtime-bound, so it can't itself be cached in the
//! singleton. See the FRED/EDGAR module docs for the full rationale). These
//! macros generate the identical boilerplate; the public `init`/
//! `init_with` functions (and their doc comments) stay hand-written
//! at each call site since their docs genuinely differ per provider.

use std::time::Duration;

/// Settings for the keyed providers' `init_with` functions.
///
/// The default is a 30 second request timeout.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct InitOptions {
    timeout: Duration,
}

impl InitOptions {
    /// Options with every setting at its default.
    pub fn new() -> Self {
        Self::default()
    }

    /// HTTP request timeout.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// The configured request timeout.
    #[doc(hidden)]
    pub fn request_timeout(&self) -> Duration {
        self.timeout
    }
}

impl Default for InitOptions {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(30),
        }
    }
}

/// Generates the `{name}` singleton struct, its `OnceLock` static, and a
/// private `set_singleton` helper that stores the API key/timeout/rate
/// limiter exactly once, mapping a repeat call to the standard
/// `FinanceError::InvalidParameter` "already initialized" error.
///
/// Call `set_singleton(api_key, timeout)` from the provider's own
/// `init_with` to keep that function's public doc comment
/// hand-written and provider-specific.
#[macro_export]
#[doc(hidden)]
macro_rules! provider_singleton_state {
    (
        name = $struct_name:ident,
        static_name = $static_name:ident,
        rate_const = $rate_const:ident,
        provider_key = $provider_key:literal,
        already_init_reason = $already_init_reason:literal $(,)?
    ) => {
        struct $struct_name {
            api_key: ::std::string::String,
            timeout: ::std::time::Duration,
            limiter: ::std::sync::Arc<$crate::support::rate_limiter::RateLimiter>,
        }

        static $static_name: ::std::sync::OnceLock<$struct_name> = ::std::sync::OnceLock::new();

        /// Store the API key/timeout/rate-limiter exactly once. A repeat call
        /// with the same key and timeout succeeds; different settings return
        /// the standard "already initialized" error.
        fn set_singleton(
            api_key: impl Into<::std::string::String>,
            timeout: ::std::time::Duration,
        ) -> $crate::error::Result<()> {
            let api_key = api_key.into();
            if api_key.trim().is_empty() {
                return Err($crate::error::FinanceError::invalid_parameter(
                    $provider_key.to_string(),
                    "API key must not be empty",
                ));
            }
            $static_name
                .set($struct_name {
                    api_key,
                    timeout,
                    limiter: ::std::sync::Arc::new(
                        $crate::support::rate_limiter::RateLimiter::new($rate_const),
                    ),
                })
                .or_else(|rejected| {
                    let held = $static_name.get();
                    let difference = if held.is_some_and(|h| h.api_key != rejected.api_key) {
                        "a different API key"
                    } else if held.is_some_and(|h| h.timeout != rejected.timeout) {
                        "a different timeout"
                    } else {
                        return Ok(());
                    };
                    Err($crate::error::FinanceError::invalid_parameter(
                        $provider_key.to_string(),
                        format!("{} with {difference}", $already_init_reason),
                    ))
                })
        }

        /// The shared rate limiter backing this provider's singleton, for
        /// health/budget introspection. `None` before `init`/
        /// `init_with` has been called.
        pub(crate) fn rate_limiter()
        -> ::std::option::Option<::std::sync::Arc<$crate::support::rate_limiter::RateLimiter>> {
            $static_name
                .get()
                .map(|s| ::std::sync::Arc::clone(&s.limiter))
        }
    };
}

/// Generates `build_client()` and `build_test_client()` for a provider whose
/// client is constructed via `$builder::new(api_key).timeout(t).build_with_limiter(limiter)`.
///
/// `build_client()` resolves the key in order: a key scoped to the running
/// dispatch (see [`crate::kit::keys`]), the singleton set by [`init`]/
/// [`init_with`], then `$env_var` (then the optional `$env_var_fallback`). It then builds a fresh client. Requires [`provider_singleton_state!`] to have been
/// invoked first in the same module (uses its `$struct_name`/`$static_name`).
#[macro_export]
#[doc(hidden)]
macro_rules! provider_build_client {
    (
        name = $struct_name:ident,
        static_name = $static_name:ident,
        rate_const = $rate_const:ident,
        provider_key = $provider_key:literal,
        env_var = $env_var:literal,
        $(env_var_fallback = $env_var_fallback:literal,)?
        provider = $provider:expr,
        builder = $builder:path,
        client_ty = $client_ty:ty $(,)?
    ) => {
        /// Build a fresh client from the singleton state.
        ///
        /// Used internally by all query functions.
        pub(crate) fn build_client() -> $crate::error::Result<$client_ty> {
            if let Some(scoped) = $crate::support::keys::scoped_key($provider_key) {
                let limiter = scoped.limiter($provider_key, $rate_const);
                return <$builder>::new(&scoped.api_key)
                    .timeout(scoped.timeout)
                    .build_with_limiter(limiter);
            }
            if $static_name.get().is_none()
                && let Some(key) = ::std::env::var($env_var)
                    .ok()
                    .filter(|key| !key.trim().is_empty())
                    $(.or_else(|| {
                        ::std::env::var($env_var_fallback)
                            .ok()
                            .filter(|key| !key.trim().is_empty())
                    }))?
            {
                let _ = $static_name.set($struct_name {
                    api_key: key,
                    timeout: ::std::time::Duration::from_secs(30),
                    limiter: ::std::sync::Arc::new(
                        $crate::support::rate_limiter::RateLimiter::new($rate_const),
                    ),
                });
            }
            let s = $static_name.get().ok_or_else(|| {
                $crate::error::FinanceError::provider_not_configured($provider, $env_var)
            })?;
            <$builder>::new(&s.api_key)
                .timeout(s.timeout)
                .build_with_limiter(::std::sync::Arc::clone(&s.limiter))
        }

        /// Build a test client pointing at a mock server URL.
        #[cfg(test)]
        pub(crate) fn build_test_client(base_url: &str) -> $crate::error::Result<$client_ty> {
            <$builder>::new("test-key")
                .timeout(::std::time::Duration::from_secs(5))
                .base_url(base_url)
                .build_with_limiter(::std::sync::Arc::new(
                    $crate::support::rate_limiter::RateLimiter::new(100.0),
                ))
        }
    };
}

/// Generates the process-global shared rate limiter for a keyless adapter.
///
/// Keyless sources have no API key to store, so the only state that must
/// outlive a single call is the token bucket. As with the keyed singletons the
/// `reqwest::Client` is deliberately *not* cached: it is runtime-bound and a
/// client built on a dropped runtime yields hyper `DispatchGone` errors.
#[macro_export]
#[doc(hidden)]
macro_rules! keyless_limiter {
    (rate = $rate_const:expr $(,)?) => {
        static SHARED_LIMITER: ::std::sync::OnceLock<
            ::std::sync::Arc<$crate::support::rate_limiter::RateLimiter>,
        > = ::std::sync::OnceLock::new();

        /// The process-global token bucket shared by every client this adapter
        /// builds, so pacing is respected across calls.
        pub(crate) fn shared_limiter()
        -> ::std::sync::Arc<$crate::support::rate_limiter::RateLimiter> {
            ::std::sync::Arc::clone(SHARED_LIMITER.get_or_init(|| {
                ::std::sync::Arc::new($crate::support::rate_limiter::RateLimiter::new($rate_const))
            }))
        }
    };
}

pub use crate::{keyless_limiter, provider_build_client, provider_singleton_state};

#[cfg(test)]
mod tests {
    use crate::error::{FinanceError, Result};
    use crate::providers::Provider;
    use crate::support::rate_limiter::RateLimiter;
    use std::sync::{Arc, OnceLock};
    use std::time::Duration;

    const RATE: f64 = 1.0;

    struct Unkeyed {
        api_key: String,
        timeout: Duration,
        limiter: Arc<RateLimiter>,
    }

    static UNKEYED: OnceLock<Unkeyed> = OnceLock::new();

    struct Builder;

    impl Builder {
        fn new(_api_key: &str) -> Self {
            Self
        }

        fn timeout(self, _timeout: Duration) -> Self {
            self
        }

        fn base_url(self, _url: &str) -> Self {
            self
        }

        fn build_with_limiter(self, _limiter: Arc<RateLimiter>) -> Result<()> {
            Ok(())
        }
    }

    provider_build_client!(
        name = Unkeyed,
        static_name = UNKEYED,
        rate_const = RATE,
        provider_key = "yahoo",
        env_var = "FINANCE_QUERY_TEST_KEY_NEVER_SET",
        provider = Provider::Yahoo,
        builder = Builder,
        client_ty = (),
    );

    #[test]
    fn a_missing_key_is_provider_not_configured() {
        assert!(build_test_client("http://127.0.0.1").is_ok());
        let error = build_client().unwrap_err();
        assert!(
            matches!(
                &error,
                FinanceError::ProviderNotConfigured { provider: Provider::Yahoo, env_var }
                    if env_var == "FINANCE_QUERY_TEST_KEY_NEVER_SET"
            ),
            "{error:?}"
        );
    }
}

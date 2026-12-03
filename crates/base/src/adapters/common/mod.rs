//! Shared internal helpers for adapter modules.

use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};
use reqwest::StatusCode;

use crate::error::{FinanceError, Result};
use crate::providers::Provider;

/// Coin id / ticker vocabulary shared by the keyless crypto exchanges.
#[allow(dead_code)] // only feature-gated adapters call it
pub mod coins;

/// Canonical chart assembly shared by the keyless crypto exchanges.
#[allow(dead_code)]
pub mod crypto_chart;

/// `YYYY-MM-DD` date-range parsing shared by calendar-style adapters.
pub mod date_range;

/// Error hygiene shared by the adapters that carry an API key.
#[allow(dead_code)]
pub mod keyed;

/// Numeric parsing shared by the macro-data adapters.
#[allow(dead_code)]
pub mod numbers;

/// Period-label resolution shared by the macro-data adapters.
#[allow(dead_code)]
pub mod periods;

/// Percent-string parsing shared by the adapters that report `"N%"` values.
#[allow(dead_code)]
pub mod percent;

/// TLS-pinned WebSocket connect shared by the streaming sources.
pub mod ws_tls;

/// Characters that must be percent-encoded inside a URL path segment.
///
/// We use a conservative set: the unreserved characters per RFC 3986
/// (`ALPHA / DIGIT / "-" / "." / "_" / "~"`) are left as-is, everything
/// else — including sub-delims, gen-delims, and `/` — is encoded. Notably
/// this does NOT apply dot-segment resolution, so `".."` survives as
/// literal `..` rather than collapsing the URL path.
const PATH_SEGMENT_ENCODE_SET: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'`')
    .add(b'{')
    .add(b'}')
    .add(b'/')
    .add(b'%')
    .add(b':')
    .add(b';')
    .add(b'=')
    .add(b'@')
    .add(b'[')
    .add(b'\\')
    .add(b']')
    .add(b'^')
    .add(b'|')
    .add(b'!')
    .add(b'$')
    .add(b'&')
    .add(b'\'')
    .add(b'(')
    .add(b')')
    .add(b'*')
    .add(b'+')
    .add(b',');

/// Percent-encode a string for safe inclusion as a URL path segment.
///
/// Encodes characters that would otherwise alter URL structure: `?`, `#`,
/// `/`, whitespace, etc. Unlike `url::Url::path_segments_mut().push`, this
/// does NOT apply RFC 3986 dot-segment removal, so a malicious input of
/// `".."` is preserved literally and cannot collapse a path component.
///
/// Use whenever a user-supplied symbol/ticker/CIK is interpolated into a
/// URL path via `format!`.
#[allow(dead_code)] // unused when no URL-building adapter feature is enabled
pub fn encode_path_segment(segment: &str) -> String {
    utf8_percent_encode(segment, PATH_SEGMENT_ENCODE_SET).to_string()
}

/// The `User-Agent` every adapter identifies itself with. Several keyless
/// public APIs (World Bank, FiscalData, Stooq, …) throttle or reject clients
/// that send no identifiable agent.
#[allow(dead_code)] // used by the keyless adapter modules
pub(crate) fn user_agent() -> String {
    format!(
        "finance-query/{} (https://github.com/Verdenroz/finance-query)",
        env!("CARGO_PKG_VERSION")
    )
}

/// Build a keyless adapter's HTTP client. Deliberately constructed per call —
/// a `reqwest::Client` is bound to the runtime that first drives it, so a
/// cached one fails with hyper `DispatchGone` once that runtime is dropped.
#[allow(dead_code)] // used by the keyless adapter modules
pub fn keyless_http_client(timeout: std::time::Duration) -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .timeout(timeout)
        .user_agent(user_agent())
        .build()?)
}

/// The error a non-2xx status maps to when the adapter has no more specific
/// reading of it. `provider` names the upstream service in the error message.
///
/// Adapters that distinguish extra statuses match those arms first and let
/// this handle the tail, so every adapter reports the same shape for the
/// statuses none of them special-case.
#[allow(dead_code)] // used by the keyless adapter modules
pub fn status_error(provider: impl Into<Option<Provider>>, status: StatusCode) -> FinanceError {
    match status {
        StatusCode::TOO_MANY_REQUESTS => FinanceError::RateLimited { retry_after: None },
        s => FinanceError::ExternalApi {
            provider: provider.into(),
            service: None,
            status: s.as_u16(),
        },
    }
}

/// Fail a non-2xx response via [`status_error`]; succeed on any 2xx.
#[allow(dead_code)] // used by the keyless adapter modules
pub fn check_status(provider: impl Into<Option<Provider>>, status: StatusCode) -> Result<()> {
    if status.is_success() {
        return Ok(());
    }
    Err(status_error(provider, status))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_symbol_unchanged() {
        assert_eq!(encode_path_segment("AAPL"), "AAPL");
    }

    #[test]
    fn dot_separated_ticker_unchanged() {
        assert_eq!(encode_path_segment("BRK.B"), "BRK.B");
    }

    #[test]
    fn question_mark_is_encoded() {
        assert_eq!(encode_path_segment("FOO?bar"), "FOO%3Fbar");
    }

    #[test]
    fn hash_is_encoded() {
        assert_eq!(encode_path_segment("FOO#bar"), "FOO%23bar");
    }

    #[test]
    fn slash_is_encoded() {
        assert_eq!(encode_path_segment("a/b"), "a%2Fb");
    }

    #[test]
    fn space_is_encoded() {
        assert_eq!(encode_path_segment("a b"), "a%20b");
    }

    #[test]
    fn dot_dot_is_preserved_literally() {
        // Critical: must NOT collapse to empty (no dot-segment removal).
        // The literal ".." characters are unreserved, so they pass through.
        assert_eq!(encode_path_segment(".."), "..");
    }

    #[test]
    fn rate_limit_status_maps_to_rate_limited() {
        assert!(matches!(
            status_error(Provider::Yahoo, StatusCode::TOO_MANY_REQUESTS),
            FinanceError::RateLimited { retry_after: None }
        ));
    }

    #[test]
    fn other_failures_carry_the_provider_and_status() {
        match status_error(Provider::Yahoo, StatusCode::BAD_GATEWAY) {
            FinanceError::ExternalApi {
                provider, status, ..
            } => {
                assert_eq!(provider, Some(Provider::Yahoo));
                assert_eq!(status, 502);
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn success_statuses_pass_check() {
        assert!(check_status(Provider::Yahoo, StatusCode::OK).is_ok());
        assert!(check_status(Provider::Yahoo, StatusCode::NO_CONTENT).is_ok());
        assert!(check_status(Provider::Yahoo, StatusCode::NOT_FOUND).is_err());
    }

    #[test]
    fn dot_dot_slash_is_encoded() {
        // The slash must be encoded so a malicious "../foo" cannot
        // navigate a path component upward in the resulting URL.
        assert_eq!(encode_path_segment("../foo"), "..%2Ffoo");
    }
}

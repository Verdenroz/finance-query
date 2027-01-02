//! Shared internal helpers for adapter modules.

use std::borrow::Cow;
use std::sync::Arc;

use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};
use reqwest::StatusCode;

use crate::error::{FinanceError, Result};
use crate::providers::Provider;

/// Coin id / ticker vocabulary shared by the keyless crypto exchanges.
pub mod coins;

/// Canonical chart assembly shared by the keyless crypto exchanges.
pub mod crypto_chart;

/// Calendar-date parsing and serde helpers for provider payloads.
pub mod dates;

/// `YYYY-MM-DD` date-range parsing shared by calendar-style adapters.
pub mod date_range;

/// Error hygiene shared by the adapters that carry an API key.
pub mod keyed;

/// Numeric parsing shared by the macro-data adapters.
pub mod numbers;

/// Period-label resolution shared by the macro-data adapters.
pub mod periods;

/// Percent-string parsing shared by the adapters that report `"N%"` values.
pub mod percent;

/// Session trimming shared by the adapters that serve one and five day charts.
pub mod sessions;

/// TLS-pinned WebSocket connect shared by the streaming sources.
pub mod ws_tls;

/// Characters that must be percent-encoded inside a URL path segment.
///
/// We use a conservative set: the unreserved characters per RFC 3986
/// (`ALPHA / DIGIT / "-" / "." / "_" / "~"`) are left as-is, everything
/// else (including sub-delims, gen-delims, and `/`) is encoded. Dot-only
/// segments are handled separately in [`encode_path_segment`].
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
/// `/`, whitespace, etc.
///
/// A segment of only `"."` or `".."` is encoded with its `%` escaped too
/// (`"%252E%252E"`). The URL parser treats `%2E` as a dot, so a single
/// encoding would still be removed as a dot segment and collapse the path;
/// the double encoding keeps it a literal segment the server rejects.
///
/// Use whenever a user-supplied symbol/ticker/CIK is interpolated into a
/// URL path via `format!`.
pub fn encode_path_segment(segment: &str) -> Cow<'_, str> {
    match segment {
        "." => Cow::Borrowed("%252E"),
        ".." => Cow::Borrowed("%252E%252E"),
        _ => utf8_percent_encode(segment, PATH_SEGMENT_ENCODE_SET).into(),
    }
}

/// Trim a symbol, rejecting one that is blank or a bare `.` or `..` with
/// [`FinanceError::InvalidParameter`] on `symbol`.
pub fn validate_symbol(symbol: &str) -> Result<&str> {
    let symbol = symbol.trim();
    if symbol.is_empty() {
        return Err(FinanceError::invalid_parameter(
            "symbol",
            "Empty symbol provided",
        ));
    }
    if matches!(symbol, "." | "..") {
        return Err(FinanceError::invalid_parameter(
            "symbol",
            format!("`{symbol}` is not a symbol"),
        ));
    }
    Ok(symbol)
}

/// [`validate_symbol`] on a stored symbol, returning `symbol` itself when
/// nothing was trimmed.
pub fn validated_symbol(symbol: &Arc<str>) -> Result<Arc<str>> {
    let symbol = trimmed_arc(symbol);
    validate_symbol(&symbol)?;
    Ok(symbol)
}

/// `symbol` without surrounding whitespace: `symbol` itself when it has none,
/// else a new `Arc`.
pub fn trimmed_arc(symbol: &Arc<str>) -> Arc<str> {
    let bytes = symbol.as_bytes();
    if let (Some(first), Some(last)) = (bytes.first(), bytes.last())
        && first.is_ascii_graphic()
        && last.is_ascii_graphic()
    {
        return Arc::clone(symbol);
    }
    let trimmed = symbol.trim();
    if trimmed.len() == symbol.len() {
        Arc::clone(symbol)
    } else {
        Arc::from(trimmed)
    }
}

/// The `User-Agent` every adapter identifies itself with. Several keyless
/// public APIs (World Bank, FiscalData, Stooq, …) throttle or reject clients
/// that send no identifiable agent.
pub(crate) fn user_agent() -> String {
    format!(
        "finance-query/{} (https://github.com/Verdenroz/finance-query)",
        env!("CARGO_PKG_VERSION")
    )
}

/// Build a keyless adapter's HTTP client. Deliberately constructed per call:
/// a `reqwest::Client` is bound to the runtime that first drives it, so a
/// cached one fails with hyper `DispatchGone` once that runtime is dropped.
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
pub fn status_error(provider: impl Into<Option<Provider>>, status: StatusCode) -> FinanceError {
    let error = match status {
        StatusCode::TOO_MANY_REQUESTS => FinanceError::rate_limited(None),
        s => FinanceError::external_api(s.as_u16()),
    };
    match provider.into() {
        Some(p) => error.with_provider(p),
        None => error,
    }
}

/// Fail a non-2xx response via [`status_error`]; succeed on any 2xx.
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
    fn dot_only_segments_do_not_collapse_the_path() {
        for segment in [".", ".."] {
            let url = reqwest::Url::parse(&format!(
                "https://example.com/v1/{}/detail",
                encode_path_segment(segment)
            ))
            .unwrap();
            assert_eq!(url.path_segments().unwrap().count(), 3, "{url}");
        }
    }

    #[test]
    fn rate_limit_status_maps_to_rate_limited() {
        assert!(matches!(
            status_error(Provider::Yahoo, StatusCode::TOO_MANY_REQUESTS),
            FinanceError::RateLimited {
                retry_after: None,
                ..
            }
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
        assert_eq!(encode_path_segment("../foo"), "..%2Ffoo");
    }
}

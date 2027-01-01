//! GraphQL error mapping from library errors.

use async_graphql::{Error, ErrorExtensions};
use chrono::NaiveDate;
use finance_query::backtesting::BacktestError;
use finance_query::{
    ErrorCategory, FinanceError, Provider, Region, SymbolError, TreasurySecurityType,
};

use crate::services::backtest::BacktestBusy;
use serde::de::DeserializeOwned;
use std::future::Future;

/// Deserialize a service-layer JSON response into its typed GraphQL shape.
///
/// Collapses the `serde_json::from_value(json).map_err(|e| async_graphql::Error::new(e.to_string()))`
/// tail repeated across nearly every resolver.
pub fn from_gql_json<T: DeserializeOwned>(json: serde_json::Value) -> Result<T, Error> {
    serde_json::from_value(json).map_err(|e| internal_error(e.to_string()))
}

/// A resolver rejected its own input; carries the `code`/`status` extensions
/// every other client-facing error has.
pub fn bad_request(message: impl Into<String>) -> Error {
    Error::new(message).extend_with(|_, e| {
        e.set("code", "BAD_REQUEST");
        e.set("status", 400);
    })
}

/// Parse a `YYYY-MM-DD` argument, rejecting anything else as a bad request.
pub fn parse_date(arg_name: &str, value: &str) -> Result<NaiveDate, Error> {
    value
        .parse()
        .map_err(|_| bad_request(format!("`{arg_name}` must be a YYYY-MM-DD date")))
}

/// Parse an optional date argument; an empty or blank value means no date.
pub fn optional_date(arg_name: &str, value: Option<&str>) -> Result<Option<NaiveDate>, Error> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| parse_date(arg_name, value))
        .transpose()
}

/// Parse an optional region code such as `US`, rejecting unknown codes.
pub fn optional_region(value: Option<&str>) -> Result<Option<Region>, Error> {
    value
        .map(|code| {
            code.parse()
                .map_err(|_| bad_request(format!("Invalid region: '{code}'")))
        })
        .transpose()
}

/// Parse comma-separated Treasury security classes, rejecting unknown ones.
pub fn security_types(csv: &str) -> Result<Vec<TreasurySecurityType>, Error> {
    let mut types = Vec::new();
    for name in csv.split(',').map(str::trim) {
        let security_type = match name.parse() {
            Ok(TreasurySecurityType::Unknown) | Err(_) => {
                return Err(bad_request(format!(
                    "Invalid securityType: '{name}'. Valid types: Bill, Note, Bond, CMB, TIPS, FRN"
                )));
            }
            Ok(security_type) => security_type,
        };
        if !types.contains(&security_type) {
            types.push(security_type);
        }
    }
    Ok(types)
}

/// Parse a `YYYY-MM-DD` argument, also accepting epoch seconds read as the UTC
/// calendar day they fall on.
pub fn date_or_epoch(arg_name: &str, value: &str) -> Result<NaiveDate, Error> {
    let value = value.trim();
    value
        .parse::<i64>()
        .ok()
        .and_then(|seconds| chrono::DateTime::from_timestamp(seconds, 0))
        .map(|instant| instant.date_naive())
        .map_or_else(|| parse_date(arg_name, value), Ok)
}

/// A failure inside the server rather than in the request.
pub fn internal_error(message: impl Into<String>) -> Error {
    Error::new(message).extend_with(|_, e| {
        e.set("code", "INTERNAL_ERROR");
        e.set("status", 500);
    })
}

/// Run a service-layer future, map its error via [`to_gql_error`], and
/// deserialize the resulting JSON into `T` in one step.
///
/// Fits the common resolver shape of "call a service, get `T` back" with no
/// intermediate processing (format transforms, pagination, filtering, ...).
/// Those still compose `to_gql_error`/`from_gql_json` directly.
pub async fn exec_gql<T, F>(fut: F) -> Result<T, Error>
where
    T: DeserializeOwned,
    F: Future<Output = Result<serde_json::Value, Box<dyn std::error::Error + Send + Sync>>>,
{
    let json = fut.await.map_err(to_gql_error)?;
    from_gql_json(json)
}

/// Convert a service-layer error into an `async_graphql::Error` with extensions.
pub fn to_gql_error(err: Box<dyn std::error::Error + Send + Sync>) -> Error {
    if let Some(fe) = err.downcast_ref::<FinanceError>() {
        return finance_error_to_gql(fe);
    }
    if err.is::<BacktestBusy>() {
        return Error::new(err.to_string()).extend_with(|_, e| {
            e.set("code", "SERVICE_UNAVAILABLE");
            e.set("status", 503);
        });
    }
    if let Some(be) = err.downcast_ref::<BacktestError>() {
        return backtest_error_to_gql(be);
    }
    internal_error(err.to_string())
}

/// A library error as a GraphQL error carrying its `code` and HTTP `status`.
pub fn finance_error_to_gql(err: &FinanceError) -> Error {
    let (code, status) = match err {
        FinanceError::SymbolNotFound { .. } => ("NOT_FOUND", 404),
        FinanceError::InvalidParameter { .. } | FinanceError::Indicator(_) => ("BAD_REQUEST", 400),
        FinanceError::RateLimited { .. } => ("RATE_LIMITED", 429),
        _ if err.category() == ErrorCategory::Timeout => ("TIMEOUT", 504),
        FinanceError::Server {
            status: status @ (404 | 429 | 504),
            ..
        } => ("SERVER_ERROR", *status),
        // Auth failures concern the server's own provider keys, not the caller.
        FinanceError::Http { .. }
        | FinanceError::Network { .. }
        | FinanceError::AuthenticationFailed { .. }
        | FinanceError::NotEntitled { .. }
        | FinanceError::Server { .. }
        | FinanceError::ExternalApi { .. }
        | FinanceError::Json { .. }
        | FinanceError::ResponseStructure { .. }
        | FinanceError::FeedParse { .. }
        | FinanceError::Provider { .. }
        | FinanceError::Stream { .. } => ("BAD_GATEWAY", 502),
        FinanceError::NotSupported { .. }
        | FinanceError::NoProviderSupports { .. }
        | FinanceError::NoProviderAvailable { .. }
        | FinanceError::ProviderNotConfigured { .. } => ("NOT_SUPPORTED", 501),
        _ => ("INTERNAL_ERROR", 500),
    };

    let retry_after = match err {
        FinanceError::RateLimited {
            retry_after: Some(wait),
            ..
        } => Some(crate::rate_limit::retry_after_seconds(*wait)),
        _ => None,
    };
    Error::new(client_message(err)).extend_with(|_, e| {
        e.set("code", code);
        e.set("status", status);
        if let Some(seconds) = retry_after {
            e.set("retryAfter", seconds);
        }
    })
}

fn backtest_error_to_gql(err: &BacktestError) -> Error {
    let (code, status) = match err {
        BacktestError::InvalidParameter { .. }
        | BacktestError::InvalidSpec { .. }
        | BacktestError::InsufficientData { .. }
        | BacktestError::Indicator(_) => ("BAD_REQUEST", 400),
        BacktestError::Chart(_) => ("BAD_GATEWAY", 502),
        _ => ("INTERNAL_ERROR", 500),
    };

    Error::new(err.to_string()).extend_with(|_, e| {
        e.set("code", code);
        e.set("status", status);
    })
}

fn transport_error(err: &FinanceError) -> Option<&reqwest::Error> {
    match err {
        FinanceError::Http { source, .. } => source.downcast_ref(),
        _ => None,
    }
}

const LIBRARY_ROUTING_HINT: &str = "; route it ";

/// Error text safe to show API clients: transport failures name only the
/// upstream host (a `reqwest::Error` renders the full request URL), a
/// rejected server credential names only the provider, and the library-only
/// `Providers::builder()` routing advice is dropped.
pub fn client_message(err: &FinanceError) -> String {
    if let FinanceError::AuthenticationFailed { provider, .. }
    | FinanceError::NotEntitled { provider, .. } = err
    {
        tracing::error!("Upstream credential refused: {err}");
        return credentials_refused(*provider);
    }
    if matches!(err, FinanceError::Http { .. }) {
        let e = transport_error(err);
        let host = e
            .and_then(|e| e.url())
            .and_then(|u| u.host_str())
            .unwrap_or("upstream");
        return request_failed(host, e.is_some_and(reqwest::Error::is_timeout));
    }
    without_routing_hint(err.to_string())
}

/// [`client_message`] for a batch's per-symbol error, which keeps only the
/// category, message and provider of the error, so a transport failure names
/// no host.
pub fn client_symbol_message(err: &SymbolError) -> String {
    match err.category {
        ErrorCategory::Auth => credentials_refused(err.provider),
        ErrorCategory::Network => request_failed("upstream", false),
        ErrorCategory::Timeout => request_failed("upstream", true),
        _ => without_routing_hint(err.message.clone()),
    }
}

fn credentials_refused(provider: Option<Provider>) -> String {
    match provider {
        Some(provider) => format!("{provider} refused the server's credentials"),
        None => "An upstream provider refused the server's credentials".to_string(),
    }
}

fn request_failed(host: &str, timed_out: bool) -> String {
    if timed_out {
        format!("Request to {host} timed out")
    } else {
        format!("Request to {host} failed")
    }
}

fn without_routing_hint(text: String) -> String {
    match text.find(LIBRARY_ROUTING_HINT) {
        Some(at) if text[..at].matches('(').count() > text[..at].matches(')').count() => {
            format!("{})", &text[..at])
        }
        Some(at) => text[..at].to_string(),
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query::{Capability, Operation};

    fn gql_status(err: &Error) -> Option<async_graphql::Value> {
        err.extensions
            .as_ref()
            .and_then(|ext| ext.get("status").cloned())
    }

    fn gql_retry_after(err: &FinanceError) -> Option<async_graphql::Value> {
        finance_error_to_gql(err)
            .extensions
            .and_then(|ext| ext.get("retryAfter").cloned())
    }

    #[test]
    fn a_rate_limit_carries_its_retry_delay_only_when_known() {
        let known = FinanceError::rate_limited(Some(std::time::Duration::from_millis(1200)));
        assert_eq!(gql_retry_after(&known), Some(async_graphql::Value::from(2)));
        assert_eq!(gql_retry_after(&FinanceError::rate_limited(None)), None);
    }

    #[test]
    fn resolver_input_errors_carry_a_400_status() {
        assert_eq!(
            gql_status(&bad_request("Invalid sector: 'x'")),
            Some(async_graphql::Value::from(400))
        );
    }

    #[test]
    fn malformed_dates_are_a_400() {
        assert!(parse_date("asOf", "2024-01-15").is_ok());
        for value in ["", "2024-02-30", "15/01/2024"] {
            let err = parse_date("asOf", value).unwrap_err();
            assert_eq!(gql_status(&err), Some(async_graphql::Value::from(400)));
        }
        for value in ["2024-02-30", "15/01/2024"] {
            let err = optional_date("endDate", Some(value)).unwrap_err();
            assert_eq!(gql_status(&err), Some(async_graphql::Value::from(400)));
        }
        for value in [None, Some(""), Some("  ")] {
            assert_eq!(optional_date("endDate", value).unwrap(), None);
        }
        assert_eq!(
            optional_date("endDate", Some("2024-01-15")).unwrap(),
            NaiveDate::from_ymd_opt(2024, 1, 15)
        );
        for value in ["2025-01-01", "1735689600", "1735775999"] {
            assert_eq!(
                date_or_epoch("date", value).unwrap().to_string(),
                "2025-01-01"
            );
        }
        for value in ["2025-02-30", "99999999999999999999", ""] {
            let err = date_or_epoch("date", value).unwrap_err();
            assert_eq!(gql_status(&err), Some(async_graphql::Value::from(400)));
        }
    }

    #[test]
    fn upstream_key_failures_name_only_the_provider() {
        let err =
            FinanceError::authentication_failed("key sk-123 rejected").with_provider(Provider::Fmp);
        assert_eq!(client_message(&err), "fmp refused the server's credentials");
        let err = FinanceError::not_entitled("plan lacks endpoint /v3/secret");
        assert!(!client_message(&err).contains("secret"));
    }

    #[test]
    fn symbol_errors_render_as_their_error_would() {
        for err in [
            FinanceError::authentication_failed("key sk-123 rejected").with_provider(Provider::Fmp),
            FinanceError::not_entitled("plan lacks endpoint /v3/secret"),
            FinanceError::no_provider_available(Capability::QUOTE, vec![Provider::Yahoo]),
            FinanceError::symbol_not_found("BAD", ""),
        ] {
            let symbol_error = SymbolError::from(&err);
            assert_eq!(client_symbol_message(&symbol_error), client_message(&err));
        }
        let network = SymbolError::from(&FinanceError::network(Provider::Fmp));
        assert_eq!(
            client_symbol_message(&network),
            "Request to upstream failed"
        );
    }

    #[test]
    fn upstream_key_failures_are_bad_gateways() {
        for err in [
            FinanceError::authentication_failed("bad key"),
            FinanceError::not_entitled("plan too small"),
        ] {
            assert_eq!(status_of(&err), Some(async_graphql::Value::from(502)));
        }
    }

    #[test]
    fn unknown_regions_and_security_types_are_a_400() {
        assert_eq!(optional_region(Some("jp")).unwrap(), Some(Region::Japan));
        assert_eq!(optional_region(None).unwrap(), None);
        let err = optional_region(Some("XX")).unwrap_err();
        assert_eq!(gql_status(&err), Some(async_graphql::Value::from(400)));

        assert_eq!(
            security_types("Bill, CMB").unwrap(),
            [
                TreasurySecurityType::Bill,
                TreasurySecurityType::CashManagementBill
            ]
        );
        let err = security_types("Bill,Bnd").unwrap_err();
        assert_eq!(gql_status(&err), Some(async_graphql::Value::from(400)));
    }

    #[test]
    fn repeated_security_types_are_kept_once() {
        assert_eq!(
            security_types("Bill,bill, Bill").unwrap(),
            [TreasurySecurityType::Bill]
        );
    }

    #[test]
    fn upstream_failures_are_bad_gateways() {
        for err in [
            FinanceError::server(400, "bad upstream request"),
            FinanceError::server(503, "unavailable"),
            FinanceError::external_api(500),
            FinanceError::response_structure("quote", "missing result"),
        ] {
            assert_eq!(
                status_of(&err),
                Some(async_graphql::Value::from(502)),
                "{err:?}"
            );
        }
    }

    #[test]
    fn upstream_not_found_rate_limit_and_timeout_statuses_pass_through() {
        for status in [404, 429, 504] {
            let err = FinanceError::server(status, "upstream");
            assert_eq!(status_of(&err), Some(async_graphql::Value::from(status)));
        }
    }

    #[test]
    fn unparseable_service_json_is_a_500() {
        let err = from_gql_json::<u32>(serde_json::json!("nope")).unwrap_err();
        assert_eq!(gql_status(&err), Some(async_graphql::Value::from(500)));
    }

    /// A `reqwest::Error` that `is_timeout()`, from a socket that accepts and
    /// never answers.
    async fn timed_out() -> reqwest::Error {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _held = listener.accept().await;
            std::future::pending::<()>().await;
        });
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_millis(50))
            .build()
            .unwrap()
            .get(format!("http://{addr}/"))
            .send()
            .await
            .unwrap_err()
    }

    fn status_of(err: &FinanceError) -> Option<async_graphql::Value> {
        finance_error_to_gql(err)
            .extensions
            .and_then(|ext| ext.get("status").cloned())
    }

    async fn refused() -> reqwest::Error {
        reqwest::Client::new()
            .get("http://127.0.0.1:1/secret/path?token=abc")
            .send()
            .await
            .unwrap_err()
    }

    fn backtest_status_of(err: &BacktestError) -> Option<async_graphql::Value> {
        backtest_error_to_gql(err)
            .extensions
            .and_then(|ext| ext.get("status").cloned())
    }

    #[test]
    fn backtest_input_errors_are_bad_requests() {
        for err in [
            BacktestError::invalid_param("initial_capital", "must be positive"),
            BacktestError::insufficient_data(50, 10),
        ] {
            assert_eq!(
                backtest_status_of(&err),
                Some(async_graphql::Value::from(400))
            );
        }
    }

    #[test]
    fn backtest_chart_failures_are_bad_gateways_and_the_rest_internal() {
        let chart = BacktestError::chart("upstream down");
        assert_eq!(
            backtest_status_of(&chart),
            Some(async_graphql::Value::from(502))
        );
        let position = BacktestError::position("bad fill");
        assert_eq!(
            backtest_status_of(&position),
            Some(async_graphql::Value::from(500))
        );
    }

    #[test]
    fn boxed_backtest_errors_are_downcast() {
        let boxed: Box<dyn std::error::Error + Send + Sync> = Box::new(
            BacktestError::invalid_param("initial_capital", "must be positive"),
        );
        let status = to_gql_error(boxed)
            .extensions
            .and_then(|e| e.get("status").cloned());
        assert_eq!(status, Some(async_graphql::Value::from(400)));
    }

    #[tokio::test]
    async fn a_keyless_transport_timeout_is_a_gateway_timeout() {
        let err = FinanceError::from(timed_out().await);
        assert_eq!(status_of(&err), Some(async_graphql::Value::from(504)));
    }

    #[tokio::test]
    async fn a_transport_failure_that_is_not_a_timeout_is_a_bad_gateway() {
        let err = FinanceError::from(refused().await);
        assert_eq!(status_of(&err), Some(async_graphql::Value::from(502)));
    }

    #[test]
    fn indicator_errors_are_bad_requests() {
        let err = FinanceError::from(finance_query::indicators::IndicatorError::LengthMismatch);
        assert_eq!(status_of(&err), Some(async_graphql::Value::from(400)));
    }

    #[test]
    fn library_timeouts_and_withheld_network_errors_use_gateway_statuses() {
        let timeout = FinanceError::timeout(std::time::Duration::from_millis(5));
        assert_eq!(status_of(&timeout), Some(async_graphql::Value::from(504)));
        let net = FinanceError::network(Provider::Fmp);
        assert_eq!(status_of(&net), Some(async_graphql::Value::from(502)));
    }

    #[tokio::test]
    async fn transport_messages_name_the_host_only() {
        let msg = client_message(&FinanceError::from(refused().await));
        assert_eq!(msg, "Request to 127.0.0.1 failed");
        let msg = client_message(&FinanceError::from(timed_out().await));
        assert_eq!(msg, "Request to 127.0.0.1 timed out");
    }

    #[test]
    fn rest_clients_never_see_the_library_routing_hint() {
        let not_supported = FinanceError::not_supported(
            Provider::Finra,
            Operation::PriceTargetSummary,
            vec![Provider::Finra, Provider::Fmp],
        );
        let all = FinanceError::no_provider_supports(
            Operation::PriceTargetSummary,
            vec![Provider::Finra, Provider::Fmp],
        );
        assert!(not_supported.to_string().contains("Providers::builder"));
        for err in [not_supported, all] {
            let msg = client_message(&err);
            assert!(!msg.contains("Providers::builder"), "{msg}");
            assert!(!msg.contains("route it"), "{msg}");
        }
    }

    #[test]
    fn dropping_the_routing_hint_keeps_the_candidate_list_closed() {
        let err = FinanceError::no_provider_available(Capability::QUOTE, vec![Provider::Yahoo]);
        assert_eq!(
            client_message(&err),
            "no provider available for quote (supported by: yahoo)"
        );
    }
}

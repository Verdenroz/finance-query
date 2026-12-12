#[cfg(feature = "backtesting")]
use finance_query::{FinanceError, backtesting::BacktestError};
#[cfg(feature = "backtesting")]
use finance_query_server::graphql::error::client_message;
use finance_query_server::graphql::literals::UnmappedVariant;
use rmcp::ErrorData as McpError;

pub fn ser_err(e: serde_json::Error) -> McpError {
    McpError::internal_error(format!("Serialization error: {e}"), None)
}

pub fn unmapped_variant(e: UnmappedVariant) -> McpError {
    McpError::internal_error(e.to_string(), None)
}

pub fn invalid_params(msg: impl Into<String>) -> McpError {
    McpError::invalid_params(msg.into(), None)
}

/// Map a library-level error (`finance_query::backtesting::BacktestError`)
/// to an `McpError` for tools like `tools::backtest` that call the library
/// directly instead of bridging through GraphQL. Caller mistakes become
/// invalid params, everything else an internal error.
#[cfg(feature = "backtesting")]
pub fn lib_err(e: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> McpError {
    let e = e.into();
    if let Some(fe) = e.downcast_ref::<FinanceError>() {
        let msg = client_message(fe);
        return match fe {
            FinanceError::SymbolNotFound { .. } | FinanceError::InvalidParameter { .. } => {
                invalid_params(msg)
            }
            _ => McpError::internal_error(msg, None),
        };
    }
    match e.downcast_ref::<BacktestError>() {
        Some(
            BacktestError::InvalidParameter { .. }
            | BacktestError::InvalidSpec { .. }
            | BacktestError::InsufficientData { .. }
            | BacktestError::Indicator(_),
        ) => invalid_params(e.to_string()),
        _ => McpError::internal_error(e.to_string(), None),
    }
}

#[cfg(all(test, feature = "backtesting"))]
mod tests {
    use super::*;
    use rmcp::model::ErrorCode;

    #[test]
    fn backtest_input_errors_are_invalid_params() {
        let err = lib_err(BacktestError::invalid_param(
            "initial_capital",
            "must be positive",
        ));
        assert_eq!(err.code, ErrorCode::INVALID_PARAMS);
        let err = lib_err(BacktestError::insufficient_data(50, 10));
        assert_eq!(err.code, ErrorCode::INVALID_PARAMS);
    }

    #[test]
    fn invalid_specs_are_invalid_params_naming_the_path() {
        let err = lib_err(BacktestError::invalid_spec(
            "entry.above[1]",
            "unknown node",
        ));
        assert_eq!(err.code, ErrorCode::INVALID_PARAMS);
        assert!(err.message.contains("entry.above[1]"));
    }

    #[test]
    fn library_parameter_errors_are_invalid_params() {
        let err = lib_err(FinanceError::InvalidParameter {
            param: "range".into(),
            reason: "too many bars".into(),
        });
        assert_eq!(err.code, ErrorCode::INVALID_PARAMS);
    }

    #[test]
    fn an_unknown_symbol_is_invalid_params() {
        let err = lib_err(FinanceError::SymbolNotFound {
            symbol: Some("ZZZZ".into()),
            context: String::new(),
        });
        assert_eq!(err.code, ErrorCode::INVALID_PARAMS);
    }

    #[test]
    fn upstream_failures_are_internal_and_sanitized() {
        let err = lib_err(FinanceError::Network {
            provider: finance_query::Provider::Fmp,
        });
        assert_eq!(err.code, ErrorCode::INTERNAL_ERROR);
        assert_eq!(
            err.message,
            client_message(&FinanceError::Network {
                provider: finance_query::Provider::Fmp,
            })
        );
    }

    #[test]
    fn other_backtest_errors_are_internal() {
        let err = lib_err(BacktestError::chart("upstream down"));
        assert_eq!(err.code, ErrorCode::INTERNAL_ERROR);
    }
}

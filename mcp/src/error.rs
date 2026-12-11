#[cfg(feature = "backtesting")]
use finance_query::backtesting::BacktestError;
use rmcp::ErrorData as McpError;

pub fn ser_err(e: serde_json::Error) -> McpError {
    McpError::internal_error(format!("Serialization error: {e}"), None)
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
    match e.downcast_ref::<BacktestError>() {
        Some(
            BacktestError::InvalidParameter { .. }
            | BacktestError::InsufficientData { .. }
            | BacktestError::IndicatorError(_),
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
    fn other_backtest_errors_are_internal() {
        let err = lib_err(BacktestError::chart("upstream down"));
        assert_eq!(err.code, ErrorCode::INTERNAL_ERROR);
    }
}

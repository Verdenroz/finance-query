//! Per-symbol failure recorded in a batch response.

use crate::error::{ErrorCategory, FinanceError};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::sync::OnceLock;

/// Why one symbol failed within a batch response.
///
/// [`FinanceError`] is neither `Clone` nor `Serialize`, so batch responses keep
/// this snapshot: the error's [`ErrorCategory`] plus its rendered message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SymbolError {
    /// Category of the underlying error
    pub category: ErrorCategory,
    /// The underlying error's message
    pub message: String,
}

impl SymbolError {
    pub(crate) fn new(category: ErrorCategory, message: impl Into<String>) -> Self {
        Self {
            category,
            message: message.into(),
        }
    }

    pub(crate) fn not_found(message: impl Into<String>) -> Self {
        Self::new(ErrorCategory::NotFound, message)
    }
}

static RENDER_MESSAGE: OnceLock<fn(&FinanceError) -> String> = OnceLock::new();

/// Builds every later [`SymbolError`] message with `render` instead of the
/// error's `Display`, for a server that shows batch errors to its clients.
/// The first call wins.
#[doc(hidden)]
pub fn render_symbol_errors_with(render: fn(&FinanceError) -> String) {
    let _ = RENDER_MESSAGE.set(render);
}

impl From<&FinanceError> for SymbolError {
    fn from(error: &FinanceError) -> Self {
        let message = RENDER_MESSAGE
            .get()
            .map_or_else(|| error.to_string(), |render| render(error));
        Self::new(error.category(), message)
    }
}

impl fmt::Display for SymbolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_category_and_message_through_serde() {
        let error = FinanceError::symbol_not_found("BAD", "");
        let snapshot = SymbolError::from(&error);
        let json = serde_json::to_value(&snapshot).unwrap();

        assert_eq!(
            json,
            serde_json::json!({ "category": "not_found", "message": "Symbol not found: BAD" })
        );
        assert_eq!(
            serde_json::from_value::<SymbolError>(json).unwrap(),
            snapshot
        );
    }
}

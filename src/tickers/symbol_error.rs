//! Per-symbol failure recorded in a batch response.

use crate::error::{ErrorCategory, FinanceError};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Why one symbol failed within a batch response.
///
/// [`FinanceError`] is neither `Clone` nor `Serialize`, so batch responses keep
/// this snapshot: the error's [`ErrorCategory`] plus its rendered message.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SymbolError {
    /// Category of the underlying error
    pub category: ErrorCategory,
    /// The underlying error's message
    pub message: String,
    #[serde(skip)]
    retriable: bool,
}

impl SymbolError {
    pub(crate) fn new(category: ErrorCategory, message: impl Into<String>) -> Self {
        Self {
            category,
            message: message.into(),
            retriable: false,
        }
    }

    /// [`FinanceError::is_retriable`] of the error this was taken from;
    /// `false` once serialized.
    pub(crate) fn is_retriable(&self) -> bool {
        self.retriable
    }

    pub(crate) fn not_found(message: impl Into<String>) -> Self {
        Self::new(ErrorCategory::NotFound, message)
    }
}

impl From<&FinanceError> for SymbolError {
    fn from(error: &FinanceError) -> Self {
        Self {
            retriable: error.is_retriable(),
            ..Self::new(error.category(), error.to_string())
        }
    }
}

impl PartialEq for SymbolError {
    fn eq(&self, other: &Self) -> bool {
        self.category == other.category && self.message == other.message
    }
}

impl Eq for SymbolError {}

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

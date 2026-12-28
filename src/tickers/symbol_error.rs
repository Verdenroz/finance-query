//! Per-symbol failure recorded in a batch response.

use crate::error::{ErrorCategory, FinanceError};
use crate::providers::Provider;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Why one symbol failed within a batch response.
///
/// [`FinanceError`] is neither `Clone` nor `Serialize`, so batch responses keep
/// this snapshot: the error's [`ErrorCategory`], its rendered message and its
/// provider.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SymbolError {
    /// Category of the underlying error
    pub category: ErrorCategory,
    /// The underlying error's message
    pub message: String,
    /// Provider the underlying error came from, when known
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<Provider>,
    #[serde(skip)]
    retriable: bool,
}

impl SymbolError {
    pub(crate) fn new(category: ErrorCategory, message: impl Into<String>) -> Self {
        Self {
            category,
            message: message.into(),
            provider: None,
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
            provider: error.provider(),
            retriable: error.is_retriable(),
            ..Self::new(error.category(), error.to_string())
        }
    }
}

impl PartialEq for SymbolError {
    fn eq(&self, other: &Self) -> bool {
        self.category == other.category
            && self.message == other.message
            && self.provider == other.provider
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

    #[test]
    fn keeps_the_provider_and_reads_a_payload_without_one() {
        let error = FinanceError::authentication_failed("bad key").with_provider(Provider::Yahoo);
        let snapshot = SymbolError::from(&error);
        assert_eq!(snapshot.provider, Some(Provider::Yahoo));
        let json = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(
            serde_json::from_value::<SymbolError>(json).unwrap(),
            snapshot
        );

        let older = serde_json::json!({ "category": "auth", "message": "bad key" });
        let read: SymbolError = serde_json::from_value(older).unwrap();
        assert_eq!(read.provider, None);
    }
}

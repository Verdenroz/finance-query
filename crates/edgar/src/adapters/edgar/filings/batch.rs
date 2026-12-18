//! Failure handling for calls that read several filings.

use finance_query_base::error::{FinanceError, Result};
use finance_query_base::providers::Provider;

/// Split one filing's result. The outer error ends the whole call; the inner
/// one is a filing that is missing or unreadable, which the caller can skip.
pub(crate) fn skippable<T>(result: Result<T>) -> Result<Result<T>> {
    match result {
        Ok(value) => Ok(Ok(value)),
        Err(FinanceError::SymbolNotFound { context, .. }) => {
            Ok(Err(FinanceError::provider_error(Provider::Edgar, context)))
        }
        Err(err @ (FinanceError::Json(_) | FinanceError::ResponseStructure { .. })) => Ok(Err(err)),
        Err(err) => Err(err),
    }
}

/// Every filing that was read, or the first filing's error when none was.
pub(crate) fn readable<T>(filings: Vec<Result<T>>) -> Result<Vec<T>> {
    let read = filings.iter().any(Result::is_ok);
    let mut values = Vec::new();
    for filing in filings {
        match filing {
            Ok(value) => values.push(value),
            Err(err) if !read => return Err(err),
            Err(_) => {}
        }
    }
    Ok(values)
}

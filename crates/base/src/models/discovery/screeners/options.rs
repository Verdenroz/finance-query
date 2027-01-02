//! Options for predefined screeners.

use crate::error::{FinanceError, Result};

/// Paging options for a predefined screener.
///
/// ```
/// # use finance_query_base as finance_query;
/// use finance_query::ScreenerOptions;
///
/// let options = ScreenerOptions::new().count(50)?.offset(50);
/// # Ok::<(), finance_query::FinanceError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct ScreenerOptions {
    count: u32,
    offset: u32,
}

impl Default for ScreenerOptions {
    fn default() -> Self {
        Self {
            count: 25,
            offset: 0,
        }
    }
}

impl ScreenerOptions {
    /// Largest page the predefined screeners serve.
    pub const MAX_COUNT: u32 = 250;

    /// Create new screener options with defaults.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the number of results.
    ///
    /// Fails with [`FinanceError::InvalidParameter`] at zero or above
    /// [`MAX_COUNT`](Self::MAX_COUNT).
    pub fn count(self, count: u32) -> Result<Self> {
        if !(1..=Self::MAX_COUNT).contains(&count) {
            return Err(FinanceError::invalid_parameter(
                "count",
                format!("must be 1 to {}", Self::MAX_COUNT),
            ));
        }
        Ok(Self { count, ..self })
    }

    /// Set the index of the first result.
    pub fn offset(mut self, offset: u32) -> Self {
        self.offset = offset;
        self
    }
}

impl ScreenerOptions {
    /// Number of results to return (default: 25, max: 250).
    pub fn get_count(&self) -> u32 {
        self.count
    }

    /// Index of the first result (default: 0).
    pub fn get_offset(&self) -> u32 {
        self.offset
    }
}

//! Options for predefined screeners.

/// Paging options for a predefined screener.
///
/// ```
/// # use finance_query_base as finance_query;
/// use finance_query::ScreenerOptions;
///
/// let options = ScreenerOptions::new().count(50).offset(50);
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
    pub fn count(mut self, count: u32) -> Self {
        self.count = count;
        self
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

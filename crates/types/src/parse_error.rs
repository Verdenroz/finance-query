//! The [`ParseEnumError`] returned by the parameter enums' `FromStr` impls.

use std::fmt;

/// A string did not name any variant of the enum being parsed.
///
/// Returned by the `FromStr` impls of the parameter enums such as
/// [`Interval`](crate::constants::Interval) and
/// [`Region`](crate::constants::Region).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ParseEnumError {
    /// Name of the type that was being parsed, e.g. `"Interval"`.
    pub kind: &'static str,
    /// The input that no variant accepted.
    pub input: String,
}

impl ParseEnumError {
    /// Creates the error for `input` rejected while parsing a `kind`.
    pub fn new(kind: &'static str, input: &str) -> Self {
        Self {
            kind,
            input: input.to_string(),
        }
    }
}

impl fmt::Display for ParseEnumError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid {}: {:?}", self.kind, self.input)?;
        if self.kind == "Interval" && self.input.trim() == "1M" {
            f.write_str(r#" is ambiguous, use "1m" (one minute) or "1mo" (one month)"#)?;
        }
        Ok(())
    }
}

impl std::error::Error for ParseEnumError {}

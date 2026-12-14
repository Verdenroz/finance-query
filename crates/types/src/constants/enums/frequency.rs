use serde::{Deserialize, Serialize};

/// Frequency for financial data (annual or quarterly)
///
/// The `alias`es mirror the shorthands [`FromStr`](std::str::FromStr) accepts, so
/// deserializing (axum query extraction, JSON) takes the same spellings parsing does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum Frequency {
    /// Annual financial data
    #[default]
    #[serde(alias = "yearly", alias = "year")]
    Annual,
    /// Quarterly financial data
    #[serde(alias = "quarter", alias = "q")]
    Quarterly,
}

impl Frequency {
    /// Convert frequency to string representation
    pub fn as_str(&self) -> &'static str {
        match self {
            Frequency::Annual => "annual",
            Frequency::Quarterly => "quarterly",
        }
    }

    /// Build a fundamental type string with frequency prefix
    ///
    /// # Example
    ///
    /// ```
    /// use finance_query::Frequency;
    ///
    /// let field = Frequency::Annual.prefix("TotalRevenue");
    /// assert_eq!(field, "annualTotalRevenue");
    /// ```
    pub fn prefix(&self, field: &str) -> String {
        format!("{}{}", self.as_str(), field)
    }
}

crate::impl_frame_enum!(Frequency {
    Annual => "annual",
    Quarterly => "quarterly",
});

impl std::str::FromStr for Frequency {
    type Err = crate::ParseEnumError;

    /// Case-insensitive; accepts `as_str()`'s canonical form plus common
    /// shorthands (`"year"`/`"yearly"`, `"quarter"`/`"q"`).
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "annual" | "yearly" | "year" => Ok(Frequency::Annual),
            "quarterly" | "quarter" | "q" => Ok(Frequency::Quarterly),
            _ => Err(crate::ParseEnumError::new("Frequency", s)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_frequency_from_str_round_trips_as_str() {
        for frequency in [Frequency::Annual, Frequency::Quarterly] {
            assert_eq!(frequency.as_str().parse(), Ok(frequency));
        }
        assert_eq!("YEARLY".parse(), Ok(Frequency::Annual));
        assert_eq!("q".parse(), Ok(Frequency::Quarterly));
        assert_eq!(
            "bogus".parse::<Frequency>(),
            Err(crate::ParseEnumError::new("Frequency", "bogus"))
        );
    }
}

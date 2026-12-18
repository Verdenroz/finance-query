use serde::{Deserialize, Serialize};

/// A fiscal quarter, as used to select an earnings call.
///
/// Parses `"Q1"`, `"q1"` or `"1"`; serializes as `"Q1"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "&'static str")]
pub enum FiscalQuarter {
    /// First fiscal quarter.
    Q1,
    /// Second fiscal quarter.
    Q2,
    /// Third fiscal quarter.
    Q3,
    /// Fourth fiscal quarter.
    Q4,
}

impl FiscalQuarter {
    /// The quarter as `"Q1"` through `"Q4"`.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Q1 => "Q1",
            Self::Q2 => "Q2",
            Self::Q3 => "Q3",
            Self::Q4 => "Q4",
        }
    }

    /// The quarter's number, 1 through 4.
    pub fn number(&self) -> u8 {
        match self {
            Self::Q1 => 1,
            Self::Q2 => 2,
            Self::Q3 => 3,
            Self::Q4 => 4,
        }
    }
}

impl std::fmt::Display for FiscalQuarter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for FiscalQuarter {
    type Err = crate::ParseEnumError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let digit = s.strip_prefix(['Q', 'q']).unwrap_or(s);
        match digit {
            "1" => Ok(Self::Q1),
            "2" => Ok(Self::Q2),
            "3" => Ok(Self::Q3),
            "4" => Ok(Self::Q4),
            _ => Err(crate::ParseEnumError::new("FiscalQuarter", s)),
        }
    }
}

impl TryFrom<String> for FiscalQuarter {
    type Error = crate::ParseEnumError;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        s.parse()
    }
}

impl From<FiscalQuarter> for &'static str {
    fn from(quarter: FiscalQuarter) -> Self {
        quarter.as_str()
    }
}

crate::impl_frame_enum!(FiscalQuarter {
    Q1 => "q1",
    Q2 => "q2",
    Q3 => "q3",
    Q4 => "q4",
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_prefixed_lowercase_and_bare_digits() {
        for input in ["Q3", "q3", "3"] {
            assert_eq!(input.parse::<FiscalQuarter>().unwrap(), FiscalQuarter::Q3);
        }
    }

    #[test]
    fn rejects_out_of_range_and_junk() {
        for input in ["Q5", "0", "", "Q", "FY", "Q1 "] {
            assert!(input.parse::<FiscalQuarter>().is_err(), "{input}");
        }
    }

    #[test]
    fn serde_round_trips_through_the_canonical_spelling() {
        let json = serde_json::to_value(FiscalQuarter::Q4).unwrap();
        assert_eq!(json, serde_json::json!("Q4"));
        let back: FiscalQuarter = serde_json::from_value(serde_json::json!("q4")).unwrap();
        assert_eq!(back, FiscalQuarter::Q4);
    }
}

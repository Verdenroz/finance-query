//! Security-identifier mapping models.
//!
//! Populated by the OpenFIGI adapter, which resolves a CUSIP, ISIN, SEDOL, or
//! FIGI to the instruments carrying it.

use finance_query_derive::Init;
use serde::{Deserialize, Serialize};

/// One instrument matching a security identifier.
///
/// A single CUSIP or ISIN maps to many instruments, one per venue the
/// security trades on, which is why resolution returns a list. Entries that
/// share a `composite_figi` are the same security on different venues; the
/// `share_class_figi` groups share classes across countries.
///
/// Obtain via `openfigi::resolve_cusip` and
/// friends.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Init)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SecurityMapping {
    /// The instrument's Financial Instrument Global Identifier.
    pub figi: String,
    /// Ticker symbol, as the venue lists it.
    pub ticker: Option<String>,
    /// Security name (usually the issuer).
    pub name: Option<String>,
    /// Exchange code: `"US"` for the composite, otherwise a venue code.
    pub exchange_code: Option<String>,
    /// FIGI of the country-level composite this instrument rolls up to.
    pub composite_figi: Option<String>,
    /// FIGI shared by every listing of this share class worldwide.
    pub share_class_figi: Option<String>,
    /// Instrument type, e.g. `"Common Stock"`, `"ETP"`.
    pub security_type: Option<String>,
    /// Market sector, e.g. `"Equity"`, `"Corp"`, `"Govt"`.
    pub market_sector: Option<String>,
}

/// Narrows which instruments a mapping returns.
///
/// The default matches every venue and only currently listed equities.
#[derive(Debug, Clone, Default, PartialEq, Eq, Init)]
#[non_exhaustive]
pub struct MappingFilter {
    /// Keep only instruments on this exchange code, e.g. `"US"` for the
    /// country composite.
    pub exchange_code: Option<String>,
    /// Also match equity instruments that are not listed on an exchange.
    pub include_unlisted: bool,
}

impl MappingFilter {
    /// Match only this exchange code, e.g. `"US"`.
    pub fn exchange_code(mut self, code: impl Into<String>) -> Self {
        self.exchange_code = Some(code.into());
        self
    }

    /// Also match equity instruments that are not listed on an exchange.
    pub fn include_unlisted(mut self, include: bool) -> Self {
        self.include_unlisted = include;
        self
    }
}

/// The kind of identifier being resolved.
///
/// Maps onto OpenFIGI's `idType` values, which are also its serialized
/// and [`Display`](std::fmt::Display) spelling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum SecurityIdKind {
    /// North American security identifier (9 characters).
    #[serde(rename = "ID_CUSIP", alias = "Cusip")]
    Cusip,
    /// International Securities Identification Number (12 characters).
    #[serde(rename = "ID_ISIN", alias = "Isin")]
    Isin,
    /// UK/Ireland security identifier (7 characters).
    #[serde(rename = "ID_SEDOL", alias = "Sedol")]
    Sedol,
    /// A FIGI, resolved to its siblings.
    #[serde(rename = "ID_BB_GLOBAL", alias = "Figi")]
    Figi,
    /// Exchange ticker symbol.
    #[serde(rename = "TICKER", alias = "Ticker")]
    Ticker,
}

impl SecurityIdKind {
    /// The `idType` string OpenFIGI expects.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cusip => "ID_CUSIP",
            Self::Isin => "ID_ISIN",
            Self::Sedol => "ID_SEDOL",
            Self::Figi => "ID_BB_GLOBAL",
            Self::Ticker => "TICKER",
        }
    }
}

impl std::fmt::Display for SecurityIdKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

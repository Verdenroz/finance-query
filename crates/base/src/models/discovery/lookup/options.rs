use crate::constants::Region;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Asset types available for lookup
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum LookupType {
    /// All asset types
    #[default]
    All,
    /// Stocks/equities
    Equity,
    /// Mutual funds
    #[serde(rename = "mutualfund")]
    MutualFund,
    /// Exchange-traded funds
    #[serde(rename = "etf")]
    Etf,
    /// Market indices
    Index,
    /// Futures contracts
    Future,
    /// Fiat currencies
    Currency,
    /// Cryptocurrencies
    Cryptocurrency,
}

impl fmt::Display for LookupType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LookupType::All => write!(f, "all"),
            LookupType::Equity => write!(f, "equity"),
            LookupType::MutualFund => write!(f, "mutualfund"),
            LookupType::Etf => write!(f, "etf"),
            LookupType::Index => write!(f, "index"),
            LookupType::Future => write!(f, "future"),
            LookupType::Currency => write!(f, "currency"),
            LookupType::Cryptocurrency => write!(f, "cryptocurrency"),
        }
    }
}

/// Lookup configuration options
#[derive(Debug, Clone)]
pub struct LookupOptions {
    /// Asset type to search for (default: All)
    lookup_type: LookupType,
    /// Maximum number of results (default: 25)
    count: u32,
    /// Include logo URLs by fetching from quotes endpoint (default: false)
    /// Note: This requires an additional API call for symbols returned
    include_logo: bool,
    /// Include pricing data (default: true)
    fetch_pricing_data: bool,
    /// Region for language/region settings. If None, uses client default.
    region: Option<Region>,
}

impl Default for LookupOptions {
    fn default() -> Self {
        Self {
            lookup_type: LookupType::All,
            count: 25,
            include_logo: false,
            fetch_pricing_data: true,
            region: None,
        }
    }
}

impl LookupOptions {
    /// Create new lookup options with defaults
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the asset type to look up
    pub fn lookup_type(mut self, lookup_type: LookupType) -> Self {
        self.lookup_type = lookup_type;
        self
    }

    /// Set maximum number of results. Zero makes `finance::lookup` fail with
    /// [`FinanceError::InvalidParameter`](crate::error::FinanceError::InvalidParameter).
    pub fn count(mut self, count: u32) -> Self {
        self.count = count;
        self
    }

    /// Enable or disable logo URL fetching
    /// Note: When enabled, an additional API call is made to fetch logos
    pub fn include_logo(mut self, include: bool) -> Self {
        self.include_logo = include;
        self
    }

    /// Enable or disable pricing data
    pub fn fetch_pricing_data(mut self, fetch: bool) -> Self {
        self.fetch_pricing_data = fetch;
        self
    }

    /// Set region for language/localization settings
    pub fn region(mut self, region: Region) -> Self {
        self.region = Some(region);
        self
    }

    /// Returns the configured `lookup_type`.
    #[doc(hidden)]
    pub fn get_lookup_type(&self) -> LookupType {
        self.lookup_type
    }

    /// Returns the configured `count`.
    #[doc(hidden)]
    pub fn get_count(&self) -> u32 {
        self.count
    }

    /// Returns the configured `include_logo`.
    #[doc(hidden)]
    pub fn get_include_logo(&self) -> bool {
        self.include_logo
    }

    /// Returns the configured `fetch_pricing_data`.
    #[doc(hidden)]
    pub fn get_fetch_pricing_data(&self) -> bool {
        self.fetch_pricing_data
    }

    /// Returns the configured `region`.
    #[doc(hidden)]
    pub fn get_region(&self) -> Option<Region> {
        self.region
    }
}

//! The [`Provider`] identifier.

use serde::de::{Error as DeError, Unexpected};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::Capability;

/// Typed identifier for a financial data provider.
///
/// Variants are feature-gated: unavailable providers are excluded at compile time.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Provider {
    #[default]
    /// Yahoo Finance (always available).
    Yahoo,
    /// Massive, formerly Polygon.io (requires `massive` feature).
    #[cfg(feature = "massive")]
    Massive,
    /// Financial Modeling Prep (requires `fmp` feature).
    #[cfg(feature = "fmp")]
    Fmp,
    /// Alpha Vantage (requires `alphavantage` feature).
    #[cfg(feature = "alphavantage")]
    AlphaVantage,
    /// CoinGecko cryptocurrency data (requires `coingecko` feature).
    #[cfg(feature = "coingecko")]
    CoinGecko,
    /// FRED economic data (requires `fred` feature).
    #[cfg(feature = "fred")]
    Fred,
    /// World Bank Open Data global macro indicators (requires `worldbank` feature, keyless).
    #[cfg(feature = "worldbank")]
    WorldBank,
    /// US Treasury FiscalData (requires `fiscaldata` feature, keyless).
    #[cfg(feature = "fiscaldata")]
    FiscalData,
    /// US Bureau of Labor Statistics (requires `bls` feature; keyless v1,
    /// keyed v2 when `BLS_API_KEY` is set).
    #[cfg(feature = "bls")]
    Bls,
    /// Frankfurter ECB reference exchange rates (requires `frankfurter` feature, keyless).
    #[cfg(feature = "frankfurter")]
    Frankfurter,
    /// Binance public market data (requires `binance` feature, keyless).
    #[cfg(feature = "binance")]
    Binance,
    /// Kraken public market data (requires `kraken` feature, keyless).
    #[cfg(feature = "kraken")]
    Kraken,
    /// FINRA daily short-sale volume (requires `finra` feature, keyless).
    #[cfg(feature = "finra")]
    Finra,
    /// DefiLlama DeFi TVL data (requires `defillama` feature, keyless).
    #[cfg(feature = "defillama")]
    DefiLlama,
    /// GDELT DOC 2.0 global news search (requires `gdelt` feature, keyless).
    #[cfg(feature = "gdelt")]
    Gdelt,
    /// CFTC Commitments of Traders futures positioning (requires `cftc`
    /// feature, keyless).
    #[cfg(feature = "cftc")]
    Cftc,
    /// Nasdaq market-wide earnings/IPO/dividend/split calendars (requires
    /// `nasdaq` feature, keyless).
    #[cfg(feature = "nasdaq")]
    Nasdaq,
    /// Wikipedia S&P 500 index-constituent table (requires `wikipedia`
    /// feature, keyless).
    #[cfg(feature = "wikipedia")]
    Wikipedia,
    /// Combined House + Senate PTR stock-trade disclosures (requires the
    /// `housetrades` and/or `senatetrades` feature, keyless).
    #[cfg(any(feature = "housetrades", feature = "senatetrades"))]
    CongressTrades,
    /// SEC EDGAR filings (always available, keyless).
    Edgar,
    /// NYSE/NASDAQ market holidays, computed locally from federal-holiday
    /// rules rather than fetched (always available, no network call).
    LocalMarketCalendar,
    /// A static table of major global exchanges (always available, no
    /// network call).
    LocalExchange,
    /// A provider supplied by a downstream crate and registered with
    /// `ProvidersBuilder::with_adapter`. Build one with
    /// [`Provider::custom`], which is the only way to obtain a [`CustomId`].
    ///
    /// Interning is per-process, so a custom id deserializes only after
    /// something in this process has constructed it.
    ///
    /// The id is held as an index rather than a string so that `Provider`
    /// stays small: it is stored in every model's `provider_id`, and a fat
    /// pointer here grows `Candle` by 22%.
    Custom(CustomId),
}

impl Provider {
    /// Parse a provider id string back to the typed variant.
    /// Returns `None` if the string doesn't match any known provider.
    /// Prefer this over string conversion to avoid panics.
    pub fn from_id_str(s: &str) -> Option<Self> {
        match s {
            "yahoo" => Some(Self::Yahoo),
            #[cfg(feature = "massive")]
            "massive" | "polygon" => Some(Self::Massive),
            #[cfg(feature = "fmp")]
            "fmp" => Some(Self::Fmp),
            #[cfg(feature = "alphavantage")]
            "alphavantage" => Some(Self::AlphaVantage),
            #[cfg(feature = "coingecko")]
            "coingecko" => Some(Self::CoinGecko),
            #[cfg(feature = "fred")]
            "fred" => Some(Self::Fred),
            #[cfg(feature = "worldbank")]
            "worldbank" => Some(Self::WorldBank),
            #[cfg(feature = "fiscaldata")]
            "fiscaldata" => Some(Self::FiscalData),
            #[cfg(feature = "bls")]
            "bls" => Some(Self::Bls),
            #[cfg(feature = "frankfurter")]
            "frankfurter" => Some(Self::Frankfurter),
            #[cfg(feature = "binance")]
            "binance" => Some(Self::Binance),
            #[cfg(feature = "kraken")]
            "kraken" => Some(Self::Kraken),
            #[cfg(feature = "finra")]
            "finra" => Some(Self::Finra),
            #[cfg(feature = "defillama")]
            "defillama" => Some(Self::DefiLlama),
            #[cfg(feature = "gdelt")]
            "gdelt" => Some(Self::Gdelt),
            #[cfg(feature = "cftc")]
            "cftc" => Some(Self::Cftc),
            #[cfg(feature = "nasdaq")]
            "nasdaq" => Some(Self::Nasdaq),
            #[cfg(feature = "wikipedia")]
            "wikipedia" => Some(Self::Wikipedia),
            #[cfg(any(feature = "housetrades", feature = "senatetrades"))]
            "congresstrades" => Some(Self::CongressTrades),
            "edgar" => Some(Self::Edgar),
            "local_market_calendar" => Some(Self::LocalMarketCalendar),
            "local_exchange" => Some(Self::LocalExchange),
            other => lookup(other).map(Self::Custom),
        }
    }

    /// A provider this crate does not build, identified by `id`.
    ///
    /// Interning is process-wide and append-only, so the same id always maps
    /// to the same value and `Provider::custom("x") == Provider::custom("x")`.
    ///
    /// This accepts any id. A built-in id or alias (see
    /// [`is_built_in_id`](Self::is_built_in_id)) is rejected later, when an
    /// adapter carrying it is registered: `ProvidersBuilder::build` returns an
    /// error whether or not that provider's feature is enabled. Such an id also
    /// never reads back as [`Provider::Custom`] through
    /// [`from_id_str`](Self::from_id_str).
    pub fn custom(id: &'static str) -> Self {
        Self::Custom(intern(id))
    }

    /// String identifier matching `ProviderCore::id`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Yahoo => "yahoo",
            #[cfg(feature = "massive")]
            Self::Massive => "massive",
            #[cfg(feature = "fmp")]
            Self::Fmp => "fmp",
            #[cfg(feature = "alphavantage")]
            Self::AlphaVantage => "alphavantage",
            #[cfg(feature = "coingecko")]
            Self::CoinGecko => "coingecko",
            #[cfg(feature = "fred")]
            Self::Fred => "fred",
            #[cfg(feature = "worldbank")]
            Self::WorldBank => "worldbank",
            #[cfg(feature = "fiscaldata")]
            Self::FiscalData => "fiscaldata",
            #[cfg(feature = "bls")]
            Self::Bls => "bls",
            #[cfg(feature = "frankfurter")]
            Self::Frankfurter => "frankfurter",
            #[cfg(feature = "binance")]
            Self::Binance => "binance",
            #[cfg(feature = "kraken")]
            Self::Kraken => "kraken",
            #[cfg(feature = "finra")]
            Self::Finra => "finra",
            #[cfg(feature = "defillama")]
            Self::DefiLlama => "defillama",
            #[cfg(feature = "gdelt")]
            Self::Gdelt => "gdelt",
            #[cfg(feature = "cftc")]
            Self::Cftc => "cftc",
            #[cfg(feature = "nasdaq")]
            Self::Nasdaq => "nasdaq",
            #[cfg(feature = "wikipedia")]
            Self::Wikipedia => "wikipedia",
            #[cfg(any(feature = "housetrades", feature = "senatetrades"))]
            Self::CongressTrades => "congresstrades",
            Self::Edgar => "edgar",
            Self::LocalMarketCalendar => "local_market_calendar",
            Self::LocalExchange => "local_exchange",
            Self::Custom(id) => id.as_str(),
        }
    }

    pub(crate) const BUILT_IN: &'static [Self] = &[
        Self::Yahoo,
        #[cfg(feature = "massive")]
        Self::Massive,
        #[cfg(feature = "fmp")]
        Self::Fmp,
        #[cfg(feature = "alphavantage")]
        Self::AlphaVantage,
        #[cfg(feature = "coingecko")]
        Self::CoinGecko,
        #[cfg(feature = "fred")]
        Self::Fred,
        #[cfg(feature = "worldbank")]
        Self::WorldBank,
        #[cfg(feature = "fiscaldata")]
        Self::FiscalData,
        #[cfg(feature = "bls")]
        Self::Bls,
        #[cfg(feature = "frankfurter")]
        Self::Frankfurter,
        #[cfg(feature = "binance")]
        Self::Binance,
        #[cfg(feature = "kraken")]
        Self::Kraken,
        #[cfg(feature = "finra")]
        Self::Finra,
        #[cfg(feature = "defillama")]
        Self::DefiLlama,
        #[cfg(feature = "gdelt")]
        Self::Gdelt,
        #[cfg(feature = "cftc")]
        Self::Cftc,
        #[cfg(feature = "nasdaq")]
        Self::Nasdaq,
        #[cfg(feature = "wikipedia")]
        Self::Wikipedia,
        #[cfg(any(feature = "housetrades", feature = "senatetrades"))]
        Self::CongressTrades,
        Self::Edgar,
        Self::LocalMarketCalendar,
        Self::LocalExchange,
    ];

    /// Whether `id` names a built-in provider or one of its aliases, whether or
    /// not that provider's feature is compiled into this build.
    pub fn is_built_in_id(id: &str) -> bool {
        BUILT_IN_IDS.contains(&id) || BUILT_IN_ALIASES.contains(&id)
    }

    /// Every built-in provider variant compiled into this build, whether or
    /// not it is configured.
    ///
    /// Custom providers are absent: they exist only once registered, and this
    /// answers from the enum rather than from a live `ProviderSet`.
    pub fn all() -> Vec<Self> {
        Self::BUILT_IN.to_vec()
    }

    /// Capability bitflags for this provider variant.
    ///
    /// [`Provider::Custom`] returns [`Capability::NONE`]. An id carries no
    /// adapter, so a custom provider's real set is the capabilities of the
    /// registered `ProviderAdapter` instance.
    pub fn capabilities(self) -> Capability {
        // Must match each adapter's `as_*` accessors; a providers test fails on drift.
        match self {
            Self::Yahoo => {
                Capability::QUOTE
                    | Capability::CHART
                    | Capability::FUNDAMENTALS
                    | Capability::CORPORATE
                    | Capability::OPTIONS
                    | Capability::DISCOVERY
                    | Capability::CALENDAR
                    | Capability::MARKET
                    | Capability::INDICES
                    | Capability::FUTURES
                    | Capability::COMMODITIES
            }
            #[cfg(feature = "massive")]
            Self::Massive => {
                Capability::QUOTE
                    | Capability::CHART
                    | Capability::FUNDAMENTALS
                    | Capability::CORPORATE
                    | Capability::OPTIONS
                    | Capability::DISCOVERY
                    | Capability::CRYPTO
                    | Capability::ECONOMIC
                    | Capability::CALENDAR
                    | Capability::FOREX
                    | Capability::INDICES
                    | Capability::FUTURES
                    | Capability::FILINGS
            }
            #[cfg(feature = "fmp")]
            Self::Fmp => {
                Capability::QUOTE
                    | Capability::CHART
                    | Capability::FUNDAMENTALS
                    | Capability::CORPORATE
                    | Capability::DISCOVERY
                    | Capability::CRYPTO
                    | Capability::CALENDAR
                    | Capability::MARKET
                    | Capability::FOREX
                    | Capability::INDICES
                    | Capability::COMMODITIES
                    | Capability::FILINGS
            }
            #[cfg(feature = "alphavantage")]
            Self::AlphaVantage => {
                Capability::QUOTE
                    | Capability::CHART
                    | Capability::FUNDAMENTALS
                    | Capability::CORPORATE
                    | Capability::OPTIONS
                    | Capability::DISCOVERY
                    | Capability::CRYPTO
                    | Capability::ECONOMIC
                    | Capability::CALENDAR
                    | Capability::MARKET
                    | Capability::FOREX
                    | Capability::COMMODITIES
                    | Capability::FILINGS
            }
            #[cfg(feature = "coingecko")]
            Self::CoinGecko => Capability::CHART | Capability::DISCOVERY | Capability::CRYPTO,
            #[cfg(feature = "fred")]
            Self::Fred => Capability::ECONOMIC | Capability::CALENDAR,
            #[cfg(feature = "worldbank")]
            Self::WorldBank => Capability::ECONOMIC,
            #[cfg(feature = "fiscaldata")]
            Self::FiscalData => Capability::ECONOMIC,
            #[cfg(feature = "bls")]
            Self::Bls => Capability::ECONOMIC,
            #[cfg(feature = "frankfurter")]
            Self::Frankfurter => Capability::FOREX,
            #[cfg(feature = "binance")]
            Self::Binance => Capability::CHART | Capability::CRYPTO,
            #[cfg(feature = "kraken")]
            Self::Kraken => Capability::CHART | Capability::CRYPTO,
            #[cfg(feature = "finra")]
            Self::Finra => Capability::FUNDAMENTALS,
            #[cfg(feature = "defillama")]
            Self::DefiLlama => Capability::CRYPTO,
            #[cfg(feature = "gdelt")]
            Self::Gdelt => Capability::CORPORATE | Capability::CRYPTO | Capability::FOREX,
            #[cfg(feature = "cftc")]
            Self::Cftc => Capability::FUTURES,
            #[cfg(feature = "nasdaq")]
            Self::Nasdaq => Capability::CALENDAR,
            #[cfg(feature = "wikipedia")]
            Self::Wikipedia => Capability::INDICES,
            #[cfg(any(feature = "housetrades", feature = "senatetrades"))]
            Self::CongressTrades => Capability::FILINGS,
            Self::Edgar => Capability::CORPORATE | Capability::DISCOVERY | Capability::FILINGS,
            Self::LocalMarketCalendar => Capability::CALENDAR,
            Self::LocalExchange => Capability::DISCOVERY,
            Self::Custom(_) => Capability::NONE,
        }
    }
}

/// Index of a custom provider id, obtained from [`Provider::custom`].
///
/// Opaque so that only an interned id can be named: the index is meaningless
/// outside the process that registered it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CustomId(u16);

impl CustomId {
    /// The id this index was interned from.
    pub fn as_str(self) -> &'static str {
        self.get().unwrap_or(UNKNOWN_CUSTOM)
    }

    fn get(self) -> Option<&'static str> {
        let ids = registry().read().ok()?;
        ids.get(self.0 as usize).copied()
    }
}

/// Only reachable past [`MAX_CUSTOM_IDS`], where `intern` stops issuing new
/// indices rather than wrapping onto another provider's identity.
const UNKNOWN_CUSTOM: &str = "custom:overflow";

/// `CustomId` is a `u16` so that `Provider` fits the padding every model
/// already had; a wider index grows `Candle` and its siblings.
const MAX_CUSTOM_IDS: usize = u16::MAX as usize;

fn registry() -> &'static std::sync::RwLock<Vec<&'static str>> {
    static IDS: std::sync::OnceLock<std::sync::RwLock<Vec<&'static str>>> =
        std::sync::OnceLock::new();
    IDS.get_or_init(|| std::sync::RwLock::new(Vec::new()))
}

fn intern(id: &'static str) -> CustomId {
    let mut ids = match registry().write() {
        Ok(ids) => ids,
        Err(poisoned) => poisoned.into_inner(),
    };
    if let Some(index) = ids.iter().position(|existing| *existing == id) {
        return CustomId(index as u16);
    }
    if ids.len() >= MAX_CUSTOM_IDS {
        return CustomId(u16::MAX);
    }
    ids.push(id);
    CustomId((ids.len() - 1) as u16)
}

fn lookup(id: &str) -> Option<CustomId> {
    if Provider::is_built_in_id(id) {
        return None;
    }
    registry()
        .read()
        .ok()?
        .iter()
        .position(|existing| *existing == id)
        .map(|index| CustomId(index as u16))
}

impl Serialize for Provider {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// Borrowed, owned, and escaped inputs all land in `visit_str`, so no shape
/// allocates. `Cow`'s own `Deserialize` always yields `Owned`.
struct IdVisitor;

impl serde::de::Visitor<'_> for IdVisitor {
    type Value = Provider;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a provider id")
    }

    fn visit_str<E: DeError>(self, v: &str) -> std::result::Result<Provider, E> {
        Provider::from_id_str(v).ok_or_else(|| E::invalid_value(Unexpected::Str(v), &self))
    }
}

impl<'de> Deserialize<'de> for Provider {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        deserializer.deserialize_str(IdVisitor)
    }
}

impl std::fmt::Display for Provider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for Provider {
    type Err = crate::ParseEnumError;

    /// Accepts the ids [`from_id_str`](Self::from_id_str) accepts.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_id_str(s).ok_or_else(|| crate::ParseEnumError::new("Provider", s))
    }
}

/// Every built-in id, including those of providers not compiled in.
const BUILT_IN_IDS: &[&str] = &[
    "yahoo",
    "massive",
    "fmp",
    "alphavantage",
    "coingecko",
    "fred",
    "worldbank",
    "fiscaldata",
    "bls",
    "frankfurter",
    "binance",
    "kraken",
    "finra",
    "defillama",
    "gdelt",
    "cftc",
    "nasdaq",
    "wikipedia",
    "congresstrades",
    "edgar",
    "local_market_calendar",
    "local_exchange",
];

/// Ids [`Provider::from_id_str`] accepts for a built-in under another name.
const BUILT_IN_ALIASES: &[&str] = &["polygon"];

/// Every built-in id, including those of providers not compiled in, so frame schemas do not
/// depend on features. The set is open: a custom provider keeps its own id as a category.
impl crate::FrameEnum for Provider {
    const OPEN: bool = true;

    const VARIANTS: &'static [&'static str] = BUILT_IN_IDS;

    fn frame_value(&self) -> &'static str {
        self.as_str()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FrameEnum;

    #[test]
    fn frame_variants_cover_every_built_in() {
        for provider in Provider::BUILT_IN {
            assert!(Provider::VARIANTS.contains(&provider.frame_value()));
        }
    }

    #[test]
    fn from_str_matches_from_id_str_and_rejects_unknown_ids() {
        assert_eq!("yahoo".parse::<Provider>().unwrap(), Provider::Yahoo);
        let err = "no-such-provider".parse::<Provider>().unwrap_err();
        assert_eq!(err.kind, "Provider");
    }

    #[test]
    fn a_custom_built_in_id_never_reads_back_as_custom() {
        for &id in BUILT_IN_IDS.iter().chain(BUILT_IN_ALIASES) {
            Provider::custom(id);
            assert!(Provider::is_built_in_id(id));
            assert_eq!(lookup(id), None, "{id}");
            assert!(!matches!(
                Provider::from_id_str(id),
                Some(Provider::Custom(_))
            ));
        }
    }

    #[cfg(not(feature = "fmp"))]
    #[test]
    fn a_built_in_id_without_its_feature_does_not_parse() {
        Provider::custom("fmp");
        assert_eq!(Provider::from_id_str("fmp"), None);
    }

    #[test]
    fn custom_providers_fall_outside_the_frame_variants() {
        let custom = Provider::custom("acme");
        assert!(!Provider::VARIANTS.contains(&custom.frame_value()));
    }

    /// Companion to `tests/it/provider_wire_format.rs`, which can only name the
    /// variants it hard-codes. The match has no wildcard, so a new variant fails
    /// to compile until it is pinned here.
    fn id_for(provider: Provider) -> &'static str {
        match provider {
            Provider::Yahoo => "yahoo",
            #[cfg(feature = "massive")]
            Provider::Massive => "massive",
            #[cfg(feature = "fmp")]
            Provider::Fmp => "fmp",
            #[cfg(feature = "alphavantage")]
            Provider::AlphaVantage => "alphavantage",
            #[cfg(feature = "coingecko")]
            Provider::CoinGecko => "coingecko",
            #[cfg(feature = "fred")]
            Provider::Fred => "fred",
            #[cfg(feature = "worldbank")]
            Provider::WorldBank => "worldbank",
            #[cfg(feature = "fiscaldata")]
            Provider::FiscalData => "fiscaldata",
            #[cfg(feature = "bls")]
            Provider::Bls => "bls",
            #[cfg(feature = "frankfurter")]
            Provider::Frankfurter => "frankfurter",
            #[cfg(feature = "binance")]
            Provider::Binance => "binance",
            #[cfg(feature = "kraken")]
            Provider::Kraken => "kraken",
            #[cfg(feature = "finra")]
            Provider::Finra => "finra",
            #[cfg(feature = "defillama")]
            Provider::DefiLlama => "defillama",
            #[cfg(feature = "gdelt")]
            Provider::Gdelt => "gdelt",
            #[cfg(feature = "cftc")]
            Provider::Cftc => "cftc",
            #[cfg(feature = "nasdaq")]
            Provider::Nasdaq => "nasdaq",
            #[cfg(feature = "wikipedia")]
            Provider::Wikipedia => "wikipedia",
            #[cfg(any(feature = "housetrades", feature = "senatetrades"))]
            Provider::CongressTrades => "congresstrades",
            Provider::Edgar => "edgar",
            Provider::LocalMarketCalendar => "local_market_calendar",
            Provider::LocalExchange => "local_exchange",
            Provider::Custom(id) => id.as_str(),
        }
    }

    /// `id_for` panics on a variant missing from the pin, but only for variants
    /// `all()` lists; this catches one missing from that hand-maintained list.
    #[test]
    fn every_variant_has_its_serialized_form_pinned() {
        const EXPECTED: usize = 4
            + cfg!(feature = "massive") as usize
            + cfg!(feature = "fmp") as usize
            + cfg!(feature = "alphavantage") as usize
            + cfg!(feature = "coingecko") as usize
            + cfg!(feature = "fred") as usize
            + cfg!(feature = "worldbank") as usize
            + cfg!(feature = "fiscaldata") as usize
            + cfg!(feature = "bls") as usize
            + cfg!(feature = "frankfurter") as usize
            + cfg!(feature = "binance") as usize
            + cfg!(feature = "kraken") as usize
            + cfg!(feature = "finra") as usize
            + cfg!(feature = "defillama") as usize
            + cfg!(feature = "gdelt") as usize
            + cfg!(feature = "cftc") as usize
            + cfg!(feature = "nasdaq") as usize
            + cfg!(feature = "wikipedia") as usize
            + cfg!(any(feature = "housetrades", feature = "senatetrades")) as usize;

        let all = Provider::all();
        assert_eq!(all.len(), EXPECTED, "Provider::all() is missing a variant");
        for provider in all {
            let id = id_for(provider);
            assert_eq!(
                serde_json::to_string(&provider).unwrap(),
                format!("\"{id}\"")
            );
            assert_eq!(provider.as_str(), id);
            assert_eq!(Provider::from_id_str(id), Some(provider));
        }
    }
}

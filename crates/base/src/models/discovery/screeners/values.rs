//! Screener-specific typed value enums.
//!
//! For region, sector, industry, and exchange values — which are shared with other
//! parts of the API — use the types from `constants`:
//!
//! | Field | Type | Module |
//! |-------|------|--------|
//! | [`EquityField::Region`] | [`Region`](finance_query_types::constants::Region) | `crate::Region` |
//! | [`EquityField::Sector`] | [`Sector`](finance_query_types::constants::sectors::Sector) | `crate::Sector` |
//! | [`EquityField::Industry`] / `finance::industry()` | [`Industry`](finance_query_types::constants::industries::Industry) | `crate::Industry` |
//! | [`EquityField::Exchange`] / [`FundField::Exchange`] | [`ExchangeCode`](finance_query_types::constants::exchange_codes::ExchangeCode) | `crate::ExchangeCode` |
//!
//! This module contains only the screener-specific value enums that have no counterpart
//! elsewhere in the library:
//!
//! | Field | Type |
//! |-------|------|
//! | [`EquityField::PeerGroup`] | [`ScreenerPeerGroup`] |
//! | [`FundField::CategoryName`] | [`ScreenerFundCategory`] |
//!
//! [`EquityField::Region`]: super::fields::EquityField::Region
//! [`EquityField::Sector`]: super::fields::EquityField::Sector
//! [`EquityField::Industry`]: super::fields::EquityField::Industry
//! [`EquityField::Exchange`]: super::fields::EquityField::Exchange
//! [`EquityField::PeerGroup`]: super::fields::EquityField::PeerGroup
//! [`FundField::Exchange`]: super::fields::FundField::Exchange
//! [`FundField::CategoryName`]: super::fields::FundField::CategoryName
//!
//! # Example
//!
//! ```
//! # use finance_query_base as finance_query;
//! use finance_query::{
//!     EquityField, EquityScreenerQuery, FundField, FundScreenerQuery, ScreenerFieldExt,
//!     Region, Sector, Industry, ExchangeCode,
//!     ScreenerPeerGroup, ScreenerFundCategory,
//! };
//!
//! let equity_query = EquityScreenerQuery::new()
//!     .add_condition(EquityField::Region.eq_str(Region::UnitedStates))
//!     .add_condition(EquityField::Sector.eq_str(Sector::Technology))
//!     .add_condition(EquityField::Exchange.eq_str(ExchangeCode::Nms))
//!     .add_condition(EquityField::Industry.eq_str(Industry::Semiconductors))
//!     .add_condition(EquityField::PeerGroup.eq_str(ScreenerPeerGroup::Semiconductors));
//!
//! let fund_query = FundScreenerQuery::new()
//!     .add_condition(FundField::Exchange.eq_str(ExchangeCode::Nas))
//!     .add_condition(FundField::CategoryName.eq_str(ScreenerFundCategory::UsLargeGrowth));
//! ```

// ============================================================================
// ScreenerPeerGroup
// ============================================================================

/// Equity peer group for screener queries.
///
/// Use with [`EquityField::PeerGroup`](super::fields::EquityField::PeerGroup) and
/// [`ScreenerFieldExt::eq_str`](super::condition::ScreenerFieldExt::eq_str).
///
/// These are Yahoo Finance's proprietary peer group classifications used to group
/// stocks for comparison purposes. Values are broader than [`Industry`](finance_query_types::constants::industries::Industry)
/// names.
///
/// # Example
///
/// ```
/// # use finance_query_base as finance_query;
/// use finance_query::{EquityField, EquityScreenerQuery, ScreenerFieldExt, ScreenerPeerGroup};
///
/// let query = EquityScreenerQuery::new()
///     .add_condition(EquityField::PeerGroup.eq_str(ScreenerPeerGroup::Semiconductors));
/// ```
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScreenerPeerGroup {
    // ── Technology ───────────────────────────────────────────────────────────
    /// "Semiconductors"
    Semiconductors,
    /// "Software & Services"
    SoftwareAndServices,

    // ── Financials ───────────────────────────────────────────────────────────
    /// "Banks"
    Banks,
    /// "Insurance"
    Insurance,

    // ── Healthcare ───────────────────────────────────────────────────────────
    /// "Pharmaceuticals"
    Pharmaceuticals,

    // ── Consumer ─────────────────────────────────────────────────────────────
    /// "Automobiles"
    Automobiles,
    /// "Auto Components"
    AutoComponents,
    /// "Food Products"
    FoodProducts,
    /// "Household Products"
    HouseholdProducts,
    /// "Media"
    Media,

    // ── Industrials ──────────────────────────────────────────────────────────
    /// "Aerospace & Defense"
    AerospaceAndDefense,
    /// "Industrial Conglomerates"
    IndustrialConglomerates,
    /// "Building Products"
    BuildingProducts,
    /// "Chemicals"
    Chemicals,
    /// "Containers & Packaging"
    ContainersAndPackaging,

    // ── Real Estate / Utilities ───────────────────────────────────────────────
    /// "Real Estate"
    RealEstate,

    // ── Commodities ───────────────────────────────────────────────────────────
    /// "Steel"
    Steel,

    // ── Other ─────────────────────────────────────────────────────────────────
    /// "Diversified Financials"
    DiversifiedFinancials,
    /// "Machinery"
    Machinery,
    /// "Healthcare"
    Healthcare,
    /// "Utilities"
    Utilities,
    /// "Technology Hardware"
    TechnologyHardware,
    /// "Retailing"
    Retailing,
    /// "Consumer Services"
    ConsumerServices,
    /// "Transportation"
    Transportation,
    /// "Commercial Services"
    CommercialServices,
    /// "Oil & Gas Producers"
    OilAndGasProducers,
    /// "Construction & Engineering"
    ConstructionAndEngineering,
    /// "Diversified Metals"
    DiversifiedMetals,
    /// "Telecommunication Services"
    TelecommunicationServices,
    /// "Electrical Equipment"
    ElectricalEquipment,
    /// "Precious Metals"
    PreciousMetals,
    /// "Textiles & Apparel"
    TextilesAndApparel,
    /// "Consumer Durables"
    ConsumerDurables,
    /// "Food Retailers"
    FoodRetailers,
    /// "Traders & Distributors"
    TradersAndDistributors,
    /// "Refiners & Pipelines"
    RefinersAndPipelines,
    /// "Energy Services"
    EnergyServices,
    /// "Transportation Infrastructure"
    TransportationInfrastructure,
    /// "Construction Materials"
    ConstructionMaterials,
    /// "Paper & Forestry"
    PaperAndForestry,
    /// "Homebuilders"
    Homebuilders,
}

impl ScreenerPeerGroup {
    /// Every variant, in declaration order.
    pub fn all() -> &'static [ScreenerPeerGroup] {
        &[
            ScreenerPeerGroup::Semiconductors,
            ScreenerPeerGroup::SoftwareAndServices,
            ScreenerPeerGroup::Banks,
            ScreenerPeerGroup::Insurance,
            ScreenerPeerGroup::Pharmaceuticals,
            ScreenerPeerGroup::Automobiles,
            ScreenerPeerGroup::AutoComponents,
            ScreenerPeerGroup::FoodProducts,
            ScreenerPeerGroup::HouseholdProducts,
            ScreenerPeerGroup::Media,
            ScreenerPeerGroup::AerospaceAndDefense,
            ScreenerPeerGroup::IndustrialConglomerates,
            ScreenerPeerGroup::BuildingProducts,
            ScreenerPeerGroup::Chemicals,
            ScreenerPeerGroup::ContainersAndPackaging,
            ScreenerPeerGroup::RealEstate,
            ScreenerPeerGroup::Steel,
            ScreenerPeerGroup::DiversifiedFinancials,
            ScreenerPeerGroup::Machinery,
            ScreenerPeerGroup::Healthcare,
            ScreenerPeerGroup::Utilities,
            ScreenerPeerGroup::TechnologyHardware,
            ScreenerPeerGroup::Retailing,
            ScreenerPeerGroup::ConsumerServices,
            ScreenerPeerGroup::Transportation,
            ScreenerPeerGroup::CommercialServices,
            ScreenerPeerGroup::OilAndGasProducers,
            ScreenerPeerGroup::ConstructionAndEngineering,
            ScreenerPeerGroup::DiversifiedMetals,
            ScreenerPeerGroup::TelecommunicationServices,
            ScreenerPeerGroup::ElectricalEquipment,
            ScreenerPeerGroup::PreciousMetals,
            ScreenerPeerGroup::TextilesAndApparel,
            ScreenerPeerGroup::ConsumerDurables,
            ScreenerPeerGroup::FoodRetailers,
            ScreenerPeerGroup::TradersAndDistributors,
            ScreenerPeerGroup::RefinersAndPipelines,
            ScreenerPeerGroup::EnergyServices,
            ScreenerPeerGroup::TransportationInfrastructure,
            ScreenerPeerGroup::ConstructionMaterials,
            ScreenerPeerGroup::PaperAndForestry,
            ScreenerPeerGroup::Homebuilders,
        ]
    }

    /// Returns the peer group name used by Yahoo Finance.
    pub fn as_str(self) -> &'static str {
        match self {
            ScreenerPeerGroup::Semiconductors => "Semiconductors",
            ScreenerPeerGroup::SoftwareAndServices => "Software & Services",
            ScreenerPeerGroup::Banks => "Banks",
            ScreenerPeerGroup::Insurance => "Insurance",
            ScreenerPeerGroup::Pharmaceuticals => "Pharmaceuticals",
            ScreenerPeerGroup::Automobiles => "Automobiles",
            ScreenerPeerGroup::AutoComponents => "Auto Components",
            ScreenerPeerGroup::FoodProducts => "Food Products",
            ScreenerPeerGroup::HouseholdProducts => "Household Products",
            ScreenerPeerGroup::Media => "Media",
            ScreenerPeerGroup::AerospaceAndDefense => "Aerospace & Defense",
            ScreenerPeerGroup::IndustrialConglomerates => "Industrial Conglomerates",
            ScreenerPeerGroup::BuildingProducts => "Building Products",
            ScreenerPeerGroup::Chemicals => "Chemicals",
            ScreenerPeerGroup::ContainersAndPackaging => "Containers & Packaging",
            ScreenerPeerGroup::RealEstate => "Real Estate",
            ScreenerPeerGroup::Steel => "Steel",
            ScreenerPeerGroup::DiversifiedFinancials => "Diversified Financials",
            ScreenerPeerGroup::Machinery => "Machinery",
            ScreenerPeerGroup::Healthcare => "Healthcare",
            ScreenerPeerGroup::Utilities => "Utilities",
            ScreenerPeerGroup::TechnologyHardware => "Technology Hardware",
            ScreenerPeerGroup::Retailing => "Retailing",
            ScreenerPeerGroup::ConsumerServices => "Consumer Services",
            ScreenerPeerGroup::Transportation => "Transportation",
            ScreenerPeerGroup::CommercialServices => "Commercial Services",
            ScreenerPeerGroup::OilAndGasProducers => "Oil & Gas Producers",
            ScreenerPeerGroup::ConstructionAndEngineering => "Construction & Engineering",
            ScreenerPeerGroup::DiversifiedMetals => "Diversified Metals",
            ScreenerPeerGroup::TelecommunicationServices => "Telecommunication Services",
            ScreenerPeerGroup::ElectricalEquipment => "Electrical Equipment",
            ScreenerPeerGroup::PreciousMetals => "Precious Metals",
            ScreenerPeerGroup::TextilesAndApparel => "Textiles & Apparel",
            ScreenerPeerGroup::ConsumerDurables => "Consumer Durables",
            ScreenerPeerGroup::FoodRetailers => "Food Retailers",
            ScreenerPeerGroup::TradersAndDistributors => "Traders & Distributors",
            ScreenerPeerGroup::RefinersAndPipelines => "Refiners & Pipelines",
            ScreenerPeerGroup::EnergyServices => "Energy Services",
            ScreenerPeerGroup::TransportationInfrastructure => "Transportation Infrastructure",
            ScreenerPeerGroup::ConstructionMaterials => "Construction Materials",
            ScreenerPeerGroup::PaperAndForestry => "Paper & Forestry",
            ScreenerPeerGroup::Homebuilders => "Homebuilders",
        }
    }
}

impl From<ScreenerPeerGroup> for String {
    fn from(v: ScreenerPeerGroup) -> Self {
        v.as_str().to_string()
    }
}

// ============================================================================
// ScreenerFundCategory
// ============================================================================

/// Morningstar fund category for mutual fund screener queries.
///
/// Use with [`FundField::CategoryName`](super::fields::FundField::CategoryName) and
/// [`ScreenerFieldExt::eq_str`](super::condition::ScreenerFieldExt::eq_str).
///
/// # Example
///
/// ```
/// # use finance_query_base as finance_query;
/// use finance_query::{FundField, FundScreenerQuery, ScreenerFieldExt, ScreenerFundCategory};
///
/// let query = FundScreenerQuery::new()
///     .add_condition(FundField::CategoryName.eq_str(ScreenerFundCategory::UsLargeGrowth));
/// ```
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScreenerFundCategory {
    // ── US Equity ─────────────────────────────────────────────────────────────
    /// "US Fund Large Blend"
    UsLargeBlend,
    /// "US Fund Large Growth"
    UsLargeGrowth,
    /// "US Fund Large Value"
    UsLargeValue,
    /// "US Fund Mid-Cap Blend"
    UsMidCapBlend,
    /// "US Fund Mid-Cap Growth"
    UsMidCapGrowth,
    /// "US Fund Mid-Cap Value"
    UsMidCapValue,
    /// "US Fund Small Blend"
    UsSmallBlend,
    /// "US Fund Small Growth"
    UsSmallGrowth,
    /// "US Fund Small Value"
    UsSmallValue,
    /// "US Fund Diversified Emerging Mkts"
    UsDiversifiedEmergingMarkets,
    /// "US Fund Foreign Large Blend"
    UsForeignLargeBlend,
    /// "US Fund Foreign Large Growth"
    UsForeignLargeGrowth,
    /// "US Fund Foreign Large Value"
    UsForeignLargeValue,
    /// "US Fund Foreign Small/Mid Blend"
    UsForeignSmallMidBlend,
    /// "US Fund Foreign Small/Mid Growth"
    UsForeignSmallMidGrowth,
    /// "US Fund Foreign Small/Mid Value"
    UsForeignSmallMidValue,

    // ── US Fixed Income ───────────────────────────────────────────────────────
    /// "US Fund Short-Term Bond"
    UsShortTermBond,
    /// "US Fund Long-Term Bond"
    UsLongTermBond,
    /// "US Fund Corporate Bond"
    UsCorporateBond,
    /// "US Fund High Yield Bond"
    UsHighYieldBond,
    /// "US Fund Ultrashort Bond"
    UsUltrashortBond,
    /// "US Fund Inflation-Protected Bond"
    UsInflationProtectedBond,
    /// "US Fund Multisector Bond"
    UsMultisectorBond,
    /// "US Fund Short Government"
    UsShortGovernment,
    /// "US Fund Intermediate Government"
    UsIntermediateGovernment,
    /// "US Fund Long Government"
    UsLongGovernment,
    /// "US Fund Muni National Interm"
    UsMuniNationalInterm,
    /// "US Fund Muni National Short"
    UsMuniNationalShort,
    /// "US Fund Muni National Long"
    UsMuniNationalLong,
    /// "US Fund Bank Loan"
    UsBankLoan,
    /// "US Fund Emerging Markets Bond"
    UsEmergingMarketsBond,

    // ── US Sector Equity ──────────────────────────────────────────────────────
    /// "US Fund Real Estate"
    UsRealEstate,
    /// "US Fund Health"
    UsHealth,
    /// "US Fund Technology"
    UsTechnology,
    /// "US Fund Natural Resources"
    UsNaturalResources,
    /// "US Fund Utilities"
    UsUtilities,
    /// "US Fund Financial"
    UsFinancial,
    /// "US Fund Energy Limited Partnership"
    UsEnergyLimitedPartnership,
    /// "US Fund Infrastructure"
    UsInfrastructure,

    // ── US Target-Date ────────────────────────────────────────────────────────
    /// "US Fund Target-Date 2025"
    UsTargetDate2025,
    /// "US Fund Target-Date 2030"
    UsTargetDate2030,
    /// "US Fund Target-Date 2035"
    UsTargetDate2035,
    /// "US Fund Target-Date 2040"
    UsTargetDate2040,
    /// "US Fund Target-Date 2045"
    UsTargetDate2045,
    /// "US Fund Target-Date 2050"
    UsTargetDate2050,
    /// "US Fund Target-Date 2055"
    UsTargetDate2055,
    /// "US Fund Target-Date Retirement"
    UsTargetDateRetirement,

    // ── US Other ──────────────────────────────────────────────────────────────
    /// "US Fund Convertibles"
    UsConvertibles,
    /// "US Fund Preferred Stock"
    UsPreferredStock,
    /// "US Fund Multialternative"
    UsMultialternative,
}

impl ScreenerFundCategory {
    /// Every variant, in declaration order.
    pub fn all() -> &'static [ScreenerFundCategory] {
        &[
            ScreenerFundCategory::UsLargeBlend,
            ScreenerFundCategory::UsLargeGrowth,
            ScreenerFundCategory::UsLargeValue,
            ScreenerFundCategory::UsMidCapBlend,
            ScreenerFundCategory::UsMidCapGrowth,
            ScreenerFundCategory::UsMidCapValue,
            ScreenerFundCategory::UsSmallBlend,
            ScreenerFundCategory::UsSmallGrowth,
            ScreenerFundCategory::UsSmallValue,
            ScreenerFundCategory::UsDiversifiedEmergingMarkets,
            ScreenerFundCategory::UsForeignLargeBlend,
            ScreenerFundCategory::UsForeignLargeGrowth,
            ScreenerFundCategory::UsForeignLargeValue,
            ScreenerFundCategory::UsForeignSmallMidBlend,
            ScreenerFundCategory::UsForeignSmallMidGrowth,
            ScreenerFundCategory::UsForeignSmallMidValue,
            ScreenerFundCategory::UsShortTermBond,
            ScreenerFundCategory::UsLongTermBond,
            ScreenerFundCategory::UsCorporateBond,
            ScreenerFundCategory::UsHighYieldBond,
            ScreenerFundCategory::UsUltrashortBond,
            ScreenerFundCategory::UsInflationProtectedBond,
            ScreenerFundCategory::UsMultisectorBond,
            ScreenerFundCategory::UsShortGovernment,
            ScreenerFundCategory::UsIntermediateGovernment,
            ScreenerFundCategory::UsLongGovernment,
            ScreenerFundCategory::UsMuniNationalInterm,
            ScreenerFundCategory::UsMuniNationalShort,
            ScreenerFundCategory::UsMuniNationalLong,
            ScreenerFundCategory::UsBankLoan,
            ScreenerFundCategory::UsEmergingMarketsBond,
            ScreenerFundCategory::UsRealEstate,
            ScreenerFundCategory::UsHealth,
            ScreenerFundCategory::UsTechnology,
            ScreenerFundCategory::UsNaturalResources,
            ScreenerFundCategory::UsUtilities,
            ScreenerFundCategory::UsFinancial,
            ScreenerFundCategory::UsEnergyLimitedPartnership,
            ScreenerFundCategory::UsInfrastructure,
            ScreenerFundCategory::UsTargetDate2025,
            ScreenerFundCategory::UsTargetDate2030,
            ScreenerFundCategory::UsTargetDate2035,
            ScreenerFundCategory::UsTargetDate2040,
            ScreenerFundCategory::UsTargetDate2045,
            ScreenerFundCategory::UsTargetDate2050,
            ScreenerFundCategory::UsTargetDate2055,
            ScreenerFundCategory::UsTargetDateRetirement,
            ScreenerFundCategory::UsConvertibles,
            ScreenerFundCategory::UsPreferredStock,
            ScreenerFundCategory::UsMultialternative,
        ]
    }

    /// Returns the fund category name used by Yahoo Finance / Morningstar.
    pub fn as_str(self) -> &'static str {
        match self {
            ScreenerFundCategory::UsLargeBlend => "US Fund Large Blend",
            ScreenerFundCategory::UsLargeGrowth => "US Fund Large Growth",
            ScreenerFundCategory::UsLargeValue => "US Fund Large Value",
            ScreenerFundCategory::UsMidCapBlend => "US Fund Mid-Cap Blend",
            ScreenerFundCategory::UsMidCapGrowth => "US Fund Mid-Cap Growth",
            ScreenerFundCategory::UsMidCapValue => "US Fund Mid-Cap Value",
            ScreenerFundCategory::UsSmallBlend => "US Fund Small Blend",
            ScreenerFundCategory::UsSmallGrowth => "US Fund Small Growth",
            ScreenerFundCategory::UsSmallValue => "US Fund Small Value",
            ScreenerFundCategory::UsDiversifiedEmergingMarkets => {
                "US Fund Diversified Emerging Mkts"
            }
            ScreenerFundCategory::UsForeignLargeBlend => "US Fund Foreign Large Blend",
            ScreenerFundCategory::UsForeignLargeGrowth => "US Fund Foreign Large Growth",
            ScreenerFundCategory::UsForeignLargeValue => "US Fund Foreign Large Value",
            ScreenerFundCategory::UsForeignSmallMidBlend => "US Fund Foreign Small/Mid Blend",
            ScreenerFundCategory::UsForeignSmallMidGrowth => "US Fund Foreign Small/Mid Growth",
            ScreenerFundCategory::UsForeignSmallMidValue => "US Fund Foreign Small/Mid Value",
            ScreenerFundCategory::UsShortTermBond => "US Fund Short-Term Bond",
            ScreenerFundCategory::UsLongTermBond => "US Fund Long-Term Bond",
            ScreenerFundCategory::UsCorporateBond => "US Fund Corporate Bond",
            ScreenerFundCategory::UsHighYieldBond => "US Fund High Yield Bond",
            ScreenerFundCategory::UsUltrashortBond => "US Fund Ultrashort Bond",
            ScreenerFundCategory::UsInflationProtectedBond => "US Fund Inflation-Protected Bond",
            ScreenerFundCategory::UsMultisectorBond => "US Fund Multisector Bond",
            ScreenerFundCategory::UsShortGovernment => "US Fund Short Government",
            ScreenerFundCategory::UsIntermediateGovernment => "US Fund Intermediate Government",
            ScreenerFundCategory::UsLongGovernment => "US Fund Long Government",
            ScreenerFundCategory::UsMuniNationalInterm => "US Fund Muni National Interm",
            ScreenerFundCategory::UsMuniNationalShort => "US Fund Muni National Short",
            ScreenerFundCategory::UsMuniNationalLong => "US Fund Muni National Long",
            ScreenerFundCategory::UsBankLoan => "US Fund Bank Loan",
            ScreenerFundCategory::UsEmergingMarketsBond => "US Fund Emerging Markets Bond",
            ScreenerFundCategory::UsRealEstate => "US Fund Real Estate",
            ScreenerFundCategory::UsHealth => "US Fund Health",
            ScreenerFundCategory::UsTechnology => "US Fund Technology",
            ScreenerFundCategory::UsNaturalResources => "US Fund Natural Resources",
            ScreenerFundCategory::UsUtilities => "US Fund Utilities",
            ScreenerFundCategory::UsFinancial => "US Fund Financial",
            ScreenerFundCategory::UsEnergyLimitedPartnership => {
                "US Fund Energy Limited Partnership"
            }
            ScreenerFundCategory::UsInfrastructure => "US Fund Infrastructure",
            ScreenerFundCategory::UsTargetDate2025 => "US Fund Target-Date 2025",
            ScreenerFundCategory::UsTargetDate2030 => "US Fund Target-Date 2030",
            ScreenerFundCategory::UsTargetDate2035 => "US Fund Target-Date 2035",
            ScreenerFundCategory::UsTargetDate2040 => "US Fund Target-Date 2040",
            ScreenerFundCategory::UsTargetDate2045 => "US Fund Target-Date 2045",
            ScreenerFundCategory::UsTargetDate2050 => "US Fund Target-Date 2050",
            ScreenerFundCategory::UsTargetDate2055 => "US Fund Target-Date 2055",
            ScreenerFundCategory::UsTargetDateRetirement => "US Fund Target-Date Retirement",
            ScreenerFundCategory::UsConvertibles => "US Fund Convertibles",
            ScreenerFundCategory::UsPreferredStock => "US Fund Preferred Stock",
            ScreenerFundCategory::UsMultialternative => "US Fund Multialternative",
        }
    }
}

impl From<ScreenerFundCategory> for String {
    fn from(v: ScreenerFundCategory) -> Self {
        v.as_str().to_string()
    }
}

impl std::str::FromStr for ScreenerPeerGroup {
    type Err = finance_query_types::ParseEnumError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::all()
            .iter()
            .find(|v| v.as_str().eq_ignore_ascii_case(s))
            .copied()
            .ok_or_else(|| finance_query_types::ParseEnumError::new("ScreenerPeerGroup", s))
    }
}

impl serde::Serialize for ScreenerPeerGroup {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> serde::Deserialize<'de> for ScreenerPeerGroup {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

impl std::str::FromStr for ScreenerFundCategory {
    type Err = finance_query_types::ParseEnumError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::all()
            .iter()
            .find(|v| v.as_str().eq_ignore_ascii_case(s))
            .copied()
            .ok_or_else(|| finance_query_types::ParseEnumError::new("ScreenerFundCategory", s))
    }
}

impl serde::Serialize for ScreenerFundCategory {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> serde::Deserialize<'de> for ScreenerFundCategory {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

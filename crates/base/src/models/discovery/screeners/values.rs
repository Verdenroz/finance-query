//! Screener-specific typed value enums.
//!
//! Region, sector, industry and exchange values are shared with other parts of the API and
//! come from `constants`. This module holds the value enums that have no counterpart elsewhere:
//!
//! | Field | Value type |
//! |-------|------------|
//! | [`EquityRegion`](super::categories::EquityRegion) | [`Region`](finance_query_types::constants::Region) |
//! | [`EquitySector`](super::categories::EquitySector) | [`Sector`](finance_query_types::constants::sectors::Sector) |
//! | [`EquityIndustry`](super::categories::EquityIndustry) | [`Industry`](finance_query_types::constants::industries::Industry) |
//! | [`EquityExchange`](super::categories::EquityExchange) / [`FundExchange`](super::categories::FundExchange) | [`ExchangeCode`](finance_query_types::constants::exchange_codes::ExchangeCode) |
//! | [`EquityPeerGroup`](super::categories::EquityPeerGroup) | [`ScreenerPeerGroup`] |
//! | [`FundCategory`](super::categories::FundCategory) | [`ScreenerFundCategory`] |
//!
//! # Example
//!
//! ```
//! # use finance_query_base as finance_query;
//! use finance_query::{
//!     EquityExchange, EquityIndustry, EquityPeerGroup, EquityRegion, EquitySector,
//!     ExchangeCode, FundCategory, FundExchange, Industry, Region, ScreenerFundCategory,
//!     ScreenerPeerGroup, Sector,
//! };
//!
//! let equity = EquityRegion.is(Region::UnitedStates)
//!     .and(EquitySector.is(Sector::Technology))
//!     .and(EquityExchange.is(ExchangeCode::Nms))
//!     .and(EquityIndustry.is(Industry::Semiconductors))
//!     .and(EquityPeerGroup.is(ScreenerPeerGroup::Semiconductors));
//!
//! let fund = FundExchange.is(ExchangeCode::Nas)
//!     .and(FundCategory.is(ScreenerFundCategory::UsLargeGrowth));
//! ```

// ============================================================================
// ScreenerPeerGroup
// ============================================================================

/// Equity peer group for screener queries.
///
/// Use with [`EquityPeerGroup`](super::categories::EquityPeerGroup).
///
/// These are Yahoo Finance's proprietary peer group classifications used to group
/// stocks for comparison purposes. Values are broader than [`Industry`](finance_query_types::constants::industries::Industry)
/// names. Yahoo also files some listings under fund peer groups ("US Fund Large Blend",
/// "EAA Fund China Equity"); those are the variants named after a fund family.
///
/// # Example
///
/// ```
/// # use finance_query_base as finance_query;
/// use finance_query::{EquityPeerGroup, EquityScreenerQuery, ScreenerPeerGroup};
///
/// let query = EquityScreenerQuery::new()
///     .filter(EquityPeerGroup.is(ScreenerPeerGroup::Semiconductors));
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
    // ── Fund peer groups ─────────────────────────────────────────────────────
    /// "China Fund Aggressive Allocation Fund"
    ChinaFundAggressiveAllocationFund,
    /// "China Fund Equity Funds"
    ChinaFundEquityFunds,
    /// "China Fund QDII Greater China Equity"
    ChinaFundQdiiGreaterChinaEquity,
    /// "China Fund QDII Sector Equity"
    ChinaFundQdiiSectorEquity,
    /// "China Fund Sector Equity Financial and Real Estate"
    ChinaFundSectorEquityFinancialAndRealEstate,
    /// "EAA CE Global Large-Cap Blend Equity"
    EaaCeGlobalLargeCapBlendEquity,
    /// "EAA CE Sector Equity Biotechnology"
    EaaCeSectorEquityBiotechnology,
    /// "EAA CE UK Small-Cap Equity"
    EaaCeUkSmallCapEquity,
    /// "EAA Fund Asia ex-Japan Equity"
    EaaFundAsiaExJapanEquity,
    /// "EAA Fund China Equity"
    EaaFundChinaEquity,
    /// "EAA Fund Denmark Equity"
    EaaFundDenmarkEquity,
    /// "EAA Fund EUR Aggressive Allocation - Global"
    EaaFundEurAggressiveAllocationGlobal,
    /// "EAA Fund EUR Corporate Bond"
    EaaFundEurCorporateBond,
    /// "EAA Fund EUR Moderate Allocation - Global"
    EaaFundEurModerateAllocationGlobal,
    /// "EAA Fund Europe Large-Cap Blend Equity"
    EaaFundEuropeLargeCapBlendEquity,
    /// "EAA Fund Eurozone Large-Cap Equity"
    EaaFundEurozoneLargeCapEquity,
    /// "EAA Fund Global Emerging Markets Equity"
    EaaFundGlobalEmergingMarketsEquity,
    /// "EAA Fund Global Flex-Cap Equity"
    EaaFundGlobalFlexCapEquity,
    /// "EAA Fund Global Large-Cap Blend Equity"
    EaaFundGlobalLargeCapBlendEquity,
    /// "EAA Fund Global Large-Cap Growth Equity"
    EaaFundGlobalLargeCapGrowthEquity,
    /// "EAA Fund Japan Large-Cap Equity"
    EaaFundJapanLargeCapEquity,
    /// "EAA Fund Other Equity"
    EaaFundOtherEquity,
    /// "EAA Fund Sector Equity Technology"
    EaaFundSectorEquityTechnology,
    /// "EAA Fund South Africa & Namibia Equity"
    EaaFundSouthAfricaNamibiaEquity,
    /// "EAA Fund US Large-Cap Blend Equity"
    EaaFundUsLargeCapBlendEquity,
    /// "EAA Fund USD Corporate Bond"
    EaaFundUsdCorporateBond,
    /// "Europe Equity Large Cap"
    EuropeEquityLargeCap,
    /// "Global Equity Large Cap"
    GlobalEquityLargeCap,
    /// "Greater China Equity"
    GreaterChinaEquity,
    /// "India Fund Large-Cap"
    IndiaFundLargeCap,
    /// "Mexico Fund Mexico Equity"
    MexicoFundMexicoEquity,
    /// "US CE Convertibles"
    UsCeConvertibles,
    /// "US CE Options-based"
    UsCeOptionsBased,
    /// "US CE Preferred Stock"
    UsCePreferredStock,
    /// "US Equity Large Cap Blend"
    UsEquityLargeCapBlend,
    /// "US Fund Large Blend"
    UsFundLargeBlend,
    /// "US Fund Technology"
    UsFundTechnology,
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
            ScreenerPeerGroup::ChinaFundAggressiveAllocationFund,
            ScreenerPeerGroup::ChinaFundEquityFunds,
            ScreenerPeerGroup::ChinaFundQdiiGreaterChinaEquity,
            ScreenerPeerGroup::ChinaFundQdiiSectorEquity,
            ScreenerPeerGroup::ChinaFundSectorEquityFinancialAndRealEstate,
            ScreenerPeerGroup::EaaCeGlobalLargeCapBlendEquity,
            ScreenerPeerGroup::EaaCeSectorEquityBiotechnology,
            ScreenerPeerGroup::EaaCeUkSmallCapEquity,
            ScreenerPeerGroup::EaaFundAsiaExJapanEquity,
            ScreenerPeerGroup::EaaFundChinaEquity,
            ScreenerPeerGroup::EaaFundDenmarkEquity,
            ScreenerPeerGroup::EaaFundEurAggressiveAllocationGlobal,
            ScreenerPeerGroup::EaaFundEurCorporateBond,
            ScreenerPeerGroup::EaaFundEurModerateAllocationGlobal,
            ScreenerPeerGroup::EaaFundEuropeLargeCapBlendEquity,
            ScreenerPeerGroup::EaaFundEurozoneLargeCapEquity,
            ScreenerPeerGroup::EaaFundGlobalEmergingMarketsEquity,
            ScreenerPeerGroup::EaaFundGlobalFlexCapEquity,
            ScreenerPeerGroup::EaaFundGlobalLargeCapBlendEquity,
            ScreenerPeerGroup::EaaFundGlobalLargeCapGrowthEquity,
            ScreenerPeerGroup::EaaFundJapanLargeCapEquity,
            ScreenerPeerGroup::EaaFundOtherEquity,
            ScreenerPeerGroup::EaaFundSectorEquityTechnology,
            ScreenerPeerGroup::EaaFundSouthAfricaNamibiaEquity,
            ScreenerPeerGroup::EaaFundUsLargeCapBlendEquity,
            ScreenerPeerGroup::EaaFundUsdCorporateBond,
            ScreenerPeerGroup::EuropeEquityLargeCap,
            ScreenerPeerGroup::GlobalEquityLargeCap,
            ScreenerPeerGroup::GreaterChinaEquity,
            ScreenerPeerGroup::IndiaFundLargeCap,
            ScreenerPeerGroup::MexicoFundMexicoEquity,
            ScreenerPeerGroup::UsCeConvertibles,
            ScreenerPeerGroup::UsCeOptionsBased,
            ScreenerPeerGroup::UsCePreferredStock,
            ScreenerPeerGroup::UsEquityLargeCapBlend,
            ScreenerPeerGroup::UsFundLargeBlend,
            ScreenerPeerGroup::UsFundTechnology,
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
            ScreenerPeerGroup::ChinaFundAggressiveAllocationFund => {
                "China Fund Aggressive Allocation Fund"
            }
            ScreenerPeerGroup::ChinaFundEquityFunds => "China Fund Equity Funds",
            ScreenerPeerGroup::ChinaFundQdiiGreaterChinaEquity => {
                "China Fund QDII Greater China Equity"
            }
            ScreenerPeerGroup::ChinaFundQdiiSectorEquity => "China Fund QDII Sector Equity",
            ScreenerPeerGroup::ChinaFundSectorEquityFinancialAndRealEstate => {
                "China Fund Sector Equity Financial and Real Estate"
            }
            ScreenerPeerGroup::EaaCeGlobalLargeCapBlendEquity => {
                "EAA CE Global Large-Cap Blend Equity"
            }
            ScreenerPeerGroup::EaaCeSectorEquityBiotechnology => {
                "EAA CE Sector Equity Biotechnology"
            }
            ScreenerPeerGroup::EaaCeUkSmallCapEquity => "EAA CE UK Small-Cap Equity",
            ScreenerPeerGroup::EaaFundAsiaExJapanEquity => "EAA Fund Asia ex-Japan Equity",
            ScreenerPeerGroup::EaaFundChinaEquity => "EAA Fund China Equity",
            ScreenerPeerGroup::EaaFundDenmarkEquity => "EAA Fund Denmark Equity",
            ScreenerPeerGroup::EaaFundEurAggressiveAllocationGlobal => {
                "EAA Fund EUR Aggressive Allocation - Global"
            }
            ScreenerPeerGroup::EaaFundEurCorporateBond => "EAA Fund EUR Corporate Bond",
            ScreenerPeerGroup::EaaFundEurModerateAllocationGlobal => {
                "EAA Fund EUR Moderate Allocation - Global"
            }
            ScreenerPeerGroup::EaaFundEuropeLargeCapBlendEquity => {
                "EAA Fund Europe Large-Cap Blend Equity"
            }
            ScreenerPeerGroup::EaaFundEurozoneLargeCapEquity => {
                "EAA Fund Eurozone Large-Cap Equity"
            }
            ScreenerPeerGroup::EaaFundGlobalEmergingMarketsEquity => {
                "EAA Fund Global Emerging Markets Equity"
            }
            ScreenerPeerGroup::EaaFundGlobalFlexCapEquity => "EAA Fund Global Flex-Cap Equity",
            ScreenerPeerGroup::EaaFundGlobalLargeCapBlendEquity => {
                "EAA Fund Global Large-Cap Blend Equity"
            }
            ScreenerPeerGroup::EaaFundGlobalLargeCapGrowthEquity => {
                "EAA Fund Global Large-Cap Growth Equity"
            }
            ScreenerPeerGroup::EaaFundJapanLargeCapEquity => "EAA Fund Japan Large-Cap Equity",
            ScreenerPeerGroup::EaaFundOtherEquity => "EAA Fund Other Equity",
            ScreenerPeerGroup::EaaFundSectorEquityTechnology => "EAA Fund Sector Equity Technology",
            ScreenerPeerGroup::EaaFundSouthAfricaNamibiaEquity => {
                "EAA Fund South Africa & Namibia Equity"
            }
            ScreenerPeerGroup::EaaFundUsLargeCapBlendEquity => "EAA Fund US Large-Cap Blend Equity",
            ScreenerPeerGroup::EaaFundUsdCorporateBond => "EAA Fund USD Corporate Bond",
            ScreenerPeerGroup::EuropeEquityLargeCap => "Europe Equity Large Cap",
            ScreenerPeerGroup::GlobalEquityLargeCap => "Global Equity Large Cap",
            ScreenerPeerGroup::GreaterChinaEquity => "Greater China Equity",
            ScreenerPeerGroup::IndiaFundLargeCap => "India Fund Large-Cap",
            ScreenerPeerGroup::MexicoFundMexicoEquity => "Mexico Fund Mexico Equity",
            ScreenerPeerGroup::UsCeConvertibles => "US CE Convertibles",
            ScreenerPeerGroup::UsCeOptionsBased => "US CE Options-based",
            ScreenerPeerGroup::UsCePreferredStock => "US CE Preferred Stock",
            ScreenerPeerGroup::UsEquityLargeCapBlend => "US Equity Large Cap Blend",
            ScreenerPeerGroup::UsFundLargeBlend => "US Fund Large Blend",
            ScreenerPeerGroup::UsFundTechnology => "US Fund Technology",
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
/// Use with [`FundCategory`](super::categories::FundCategory).
///
/// # Example
///
/// ```
/// # use finance_query_base as finance_query;
/// use finance_query::{FundCategory, FundScreenerQuery, ScreenerFundCategory};
///
/// let query = FundScreenerQuery::new()
///     .filter(FundCategory.is(ScreenerFundCategory::UsLargeGrowth));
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

    // ── Plain names ───────────────────────────────────────────────────────────
    /// "Commodities Broad Basket"
    CommoditiesBroadBasket,
    /// "Emerging-Markets Local-Currency Bond"
    EmergingMarketsLocalCurrencyBond,
    /// "Equity Energy"
    EquityEnergy,
    /// "Equity Precious Metals"
    EquityPreciousMetals,
    /// "Europe Stock"
    EuropeStock,
    /// "Global Real Estate"
    GlobalRealEstate,
    /// "High Yield Muni"
    HighYieldMuni,
    /// "Intermediate-Term Bond"
    IntermediateTermBond,
    /// "Japan Stock"
    JapanStock,
    /// "Long-Short Equity"
    LongShortEquity,
    /// "Market Neutral"
    MarketNeutral,
    /// "Muni California Intermediate"
    MuniCaliforniaIntermediate,
    /// "Muni California Long"
    MuniCaliforniaLong,
    /// "Muni Massachusetts"
    MuniMassachusetts,
    /// "Muni Minnesota"
    MuniMinnesota,
    /// "Muni New Jersey"
    MuniNewJersey,
    /// "Muni New York Intermediate"
    MuniNewYorkIntermediate,
    /// "Muni New York Long"
    MuniNewYorkLong,
    /// "Muni Ohio"
    MuniOhio,
    /// "Muni Pennsylvania"
    MuniPennsylvania,
    /// "Muni Single State Interm"
    MuniSingleStateIntermediate,
    /// "Muni Single State Long"
    MuniSingleStateLong,
    /// "Muni Single State Short"
    MuniSingleStateShort,
    /// "Nontraditional Bond"
    NontraditionalBond,
    /// "Other"
    Other,
    /// "Other Allocation"
    OtherAllocation,
    /// "Pacific/Asia ex-Japan Stk"
    PacificAsiaExJapanStock,
    /// "Tactical Allocation"
    TacticalAllocation,
    /// "Target-Date 2000-2010"
    TargetDate2000To2010,
    /// "Target-Date 2015"
    TargetDate2015,
    /// "Target-Date 2020"
    TargetDate2020,
    /// "Trading - Leveraged/Inverse Equity"
    TradingLeveragedInverseEquity,
    /// "Trading--Inverse Equity"
    TradingInverseEquity,
    /// "Trading--Leveraged Equity"
    TradingLeveragedEquity,
    /// "World Stock"
    WorldStock,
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
            ScreenerFundCategory::CommoditiesBroadBasket,
            ScreenerFundCategory::EmergingMarketsLocalCurrencyBond,
            ScreenerFundCategory::EquityEnergy,
            ScreenerFundCategory::EquityPreciousMetals,
            ScreenerFundCategory::EuropeStock,
            ScreenerFundCategory::GlobalRealEstate,
            ScreenerFundCategory::HighYieldMuni,
            ScreenerFundCategory::IntermediateTermBond,
            ScreenerFundCategory::JapanStock,
            ScreenerFundCategory::LongShortEquity,
            ScreenerFundCategory::MarketNeutral,
            ScreenerFundCategory::MuniCaliforniaIntermediate,
            ScreenerFundCategory::MuniCaliforniaLong,
            ScreenerFundCategory::MuniMassachusetts,
            ScreenerFundCategory::MuniMinnesota,
            ScreenerFundCategory::MuniNewJersey,
            ScreenerFundCategory::MuniNewYorkIntermediate,
            ScreenerFundCategory::MuniNewYorkLong,
            ScreenerFundCategory::MuniOhio,
            ScreenerFundCategory::MuniPennsylvania,
            ScreenerFundCategory::MuniSingleStateIntermediate,
            ScreenerFundCategory::MuniSingleStateLong,
            ScreenerFundCategory::MuniSingleStateShort,
            ScreenerFundCategory::NontraditionalBond,
            ScreenerFundCategory::Other,
            ScreenerFundCategory::OtherAllocation,
            ScreenerFundCategory::PacificAsiaExJapanStock,
            ScreenerFundCategory::TacticalAllocation,
            ScreenerFundCategory::TargetDate2000To2010,
            ScreenerFundCategory::TargetDate2015,
            ScreenerFundCategory::TargetDate2020,
            ScreenerFundCategory::TradingLeveragedInverseEquity,
            ScreenerFundCategory::TradingInverseEquity,
            ScreenerFundCategory::TradingLeveragedEquity,
            ScreenerFundCategory::WorldStock,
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
            ScreenerFundCategory::CommoditiesBroadBasket => "Commodities Broad Basket",
            ScreenerFundCategory::EmergingMarketsLocalCurrencyBond => {
                "Emerging-Markets Local-Currency Bond"
            }
            ScreenerFundCategory::EquityEnergy => "Equity Energy",
            ScreenerFundCategory::EquityPreciousMetals => "Equity Precious Metals",
            ScreenerFundCategory::EuropeStock => "Europe Stock",
            ScreenerFundCategory::GlobalRealEstate => "Global Real Estate",
            ScreenerFundCategory::HighYieldMuni => "High Yield Muni",
            ScreenerFundCategory::IntermediateTermBond => "Intermediate-Term Bond",
            ScreenerFundCategory::JapanStock => "Japan Stock",
            ScreenerFundCategory::LongShortEquity => "Long-Short Equity",
            ScreenerFundCategory::MarketNeutral => "Market Neutral",
            ScreenerFundCategory::MuniCaliforniaIntermediate => "Muni California Intermediate",
            ScreenerFundCategory::MuniCaliforniaLong => "Muni California Long",
            ScreenerFundCategory::MuniMassachusetts => "Muni Massachusetts",
            ScreenerFundCategory::MuniMinnesota => "Muni Minnesota",
            ScreenerFundCategory::MuniNewJersey => "Muni New Jersey",
            ScreenerFundCategory::MuniNewYorkIntermediate => "Muni New York Intermediate",
            ScreenerFundCategory::MuniNewYorkLong => "Muni New York Long",
            ScreenerFundCategory::MuniOhio => "Muni Ohio",
            ScreenerFundCategory::MuniPennsylvania => "Muni Pennsylvania",
            ScreenerFundCategory::MuniSingleStateIntermediate => "Muni Single State Interm",
            ScreenerFundCategory::MuniSingleStateLong => "Muni Single State Long",
            ScreenerFundCategory::MuniSingleStateShort => "Muni Single State Short",
            ScreenerFundCategory::NontraditionalBond => "Nontraditional Bond",
            ScreenerFundCategory::Other => "Other",
            ScreenerFundCategory::OtherAllocation => "Other Allocation",
            ScreenerFundCategory::PacificAsiaExJapanStock => "Pacific/Asia ex-Japan Stk",
            ScreenerFundCategory::TacticalAllocation => "Tactical Allocation",
            ScreenerFundCategory::TargetDate2000To2010 => "Target-Date 2000-2010",
            ScreenerFundCategory::TargetDate2015 => "Target-Date 2015",
            ScreenerFundCategory::TargetDate2020 => "Target-Date 2020",
            ScreenerFundCategory::TradingLeveragedInverseEquity => {
                "Trading - Leveraged/Inverse Equity"
            }
            ScreenerFundCategory::TradingInverseEquity => "Trading--Inverse Equity",
            ScreenerFundCategory::TradingLeveragedEquity => "Trading--Leveraged Equity",
            ScreenerFundCategory::WorldStock => "World Stock",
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

/// Predefined Yahoo Finance screener selector
///
/// Passed to `finance::screener()` or `client.get_screener()` to select one of the
/// 15 built-in Yahoo Finance screeners (equity or fund).
///
/// The `alias`es mirror the shorthands [`FromStr`](std::str::FromStr) accepts, so
/// deserializing (axum path extraction, JSON) takes the same spellings parsing does.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Screener {
    // Equity screeners
    /// Small caps with high EPS growth, sorted by volume
    AggressiveSmallCaps,
    /// Top gaining stocks (>3% change, >$2B market cap)
    #[serde(alias = "gainers")]
    DayGainers,
    /// Top losing stocks (<-2.5% change, >$2B market cap)
    #[serde(alias = "losers")]
    DayLosers,
    /// Tech stocks with 25%+ revenue and EPS growth
    #[serde(alias = "growth-tech")]
    GrowthTechnologyStocks,
    /// Most actively traded stocks by volume
    #[serde(alias = "actives")]
    MostActives,
    /// Stocks with highest short interest percentage
    #[serde(alias = "most-shorted")]
    MostShortedStocks,
    /// Small cap gainers (<$2B market cap)
    SmallCapGainers,
    /// Low P/E (<20), low PEG (<1), high EPS growth (25%+)
    #[serde(alias = "undervalued-growth")]
    UndervaluedGrowthStocks,
    /// Large caps ($10B-$100B) with low P/E and PEG
    #[serde(alias = "undervalued-large")]
    UndervaluedLargeCaps,
    // Fund screeners
    /// Low-risk foreign large cap funds (4-5 star rated)
    ConservativeForeignFunds,
    /// High yield bond funds (4-5 star rated)
    HighYieldBond,
    /// Large blend core funds (4-5 star rated)
    PortfolioAnchors,
    /// Large growth funds (4-5 star rated)
    SolidLargeGrowthFunds,
    /// Mid-cap growth funds (4-5 star rated)
    SolidMidcapGrowthFunds,
    /// Top performing mutual funds by percent change
    TopMutualFunds,
}

impl Screener {
    /// The snake_case `scrIds` value Yahoo Finance names the screener by.
    #[doc(hidden)]
    pub fn as_scr_id(&self) -> &'static str {
        match self {
            Screener::AggressiveSmallCaps => "aggressive_small_caps",
            Screener::DayGainers => "day_gainers",
            Screener::DayLosers => "day_losers",
            Screener::GrowthTechnologyStocks => "growth_technology_stocks",
            Screener::MostActives => "most_actives",
            Screener::MostShortedStocks => "most_shorted_stocks",
            Screener::SmallCapGainers => "small_cap_gainers",
            Screener::UndervaluedGrowthStocks => "undervalued_growth_stocks",
            Screener::UndervaluedLargeCaps => "undervalued_large_caps",
            Screener::ConservativeForeignFunds => "conservative_foreign_funds",
            Screener::HighYieldBond => "high_yield_bond",
            Screener::PortfolioAnchors => "portfolio_anchors",
            Screener::SolidLargeGrowthFunds => "solid_large_growth_funds",
            Screener::SolidMidcapGrowthFunds => "solid_midcap_growth_funds",
            Screener::TopMutualFunds => "top_mutual_funds",
        }
    }

    /// The kebab-case name used on every surface, such as `most-actives`.
    pub fn as_str(&self) -> &'static str {
        match self {
            Screener::AggressiveSmallCaps => "aggressive-small-caps",
            Screener::DayGainers => "day-gainers",
            Screener::DayLosers => "day-losers",
            Screener::GrowthTechnologyStocks => "growth-technology-stocks",
            Screener::MostActives => "most-actives",
            Screener::MostShortedStocks => "most-shorted-stocks",
            Screener::SmallCapGainers => "small-cap-gainers",
            Screener::UndervaluedGrowthStocks => "undervalued-growth-stocks",
            Screener::UndervaluedLargeCaps => "undervalued-large-caps",
            Screener::ConservativeForeignFunds => "conservative-foreign-funds",
            Screener::HighYieldBond => "high-yield-bond",
            Screener::PortfolioAnchors => "portfolio-anchors",
            Screener::SolidLargeGrowthFunds => "solid-large-growth-funds",
            Screener::SolidMidcapGrowthFunds => "solid-midcap-growth-funds",
            Screener::TopMutualFunds => "top-mutual-funds",
        }
    }

    /// Get all screener types as an array
    pub fn all() -> &'static [Screener] {
        &[
            Screener::AggressiveSmallCaps,
            Screener::DayGainers,
            Screener::DayLosers,
            Screener::GrowthTechnologyStocks,
            Screener::MostActives,
            Screener::MostShortedStocks,
            Screener::SmallCapGainers,
            Screener::UndervaluedGrowthStocks,
            Screener::UndervaluedLargeCaps,
            Screener::ConservativeForeignFunds,
            Screener::HighYieldBond,
            Screener::PortfolioAnchors,
            Screener::SolidLargeGrowthFunds,
            Screener::SolidMidcapGrowthFunds,
            Screener::TopMutualFunds,
        ]
    }
}

impl std::fmt::Display for Screener {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for Screener {
    type Err = crate::ParseEnumError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().replace('_', "-").as_str() {
            "aggressive-small-caps" => Ok(Screener::AggressiveSmallCaps),
            "day-gainers" | "gainers" => Ok(Screener::DayGainers),
            "day-losers" | "losers" => Ok(Screener::DayLosers),
            "growth-technology-stocks" | "growth-tech" => Ok(Screener::GrowthTechnologyStocks),
            "most-actives" | "actives" => Ok(Screener::MostActives),
            "most-shorted-stocks" | "most-shorted" => Ok(Screener::MostShortedStocks),
            "small-cap-gainers" => Ok(Screener::SmallCapGainers),
            "undervalued-growth-stocks" | "undervalued-growth" => {
                Ok(Screener::UndervaluedGrowthStocks)
            }
            "undervalued-large-caps" | "undervalued-large" => Ok(Screener::UndervaluedLargeCaps),
            "conservative-foreign-funds" => Ok(Screener::ConservativeForeignFunds),
            "high-yield-bond" => Ok(Screener::HighYieldBond),
            "portfolio-anchors" => Ok(Screener::PortfolioAnchors),
            "solid-large-growth-funds" => Ok(Screener::SolidLargeGrowthFunds),
            "solid-midcap-growth-funds" => Ok(Screener::SolidMidcapGrowthFunds),
            "top-mutual-funds" => Ok(Screener::TopMutualFunds),
            _ => Err(crate::ParseEnumError::new("Screener", s)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kebab_name_round_trips_through_every_surface() {
        for screener in Screener::all() {
            assert_eq!(screener.to_string(), screener.as_str());
            assert_eq!(screener.as_str().parse::<Screener>().unwrap(), *screener);
            assert_eq!(
                serde_json::to_value(screener).unwrap(),
                serde_json::json!(screener.as_str())
            );
        }
    }
}

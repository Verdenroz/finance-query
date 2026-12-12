//! Wire shape of the `topHoldings` quoteSummary module. The module is
//! camelCase, but its rating and sector entries are single-key maps with
//! snake_case keys.

use finance_query_base::init;
use finance_query_base::models::corporate::top_holdings::{
    BondHoldings, BondRating, EquityHoldings, Holding, SectorWeighting, TopHoldings,
};
use finance_query_base::models::quote::FormattedValue;
use serde::Deserialize;

type Pct = Option<FormattedValue<f64>>;

/// `topHoldings` module.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct TopHoldingsDTO {
    #[serde(default)]
    max_age: Option<i64>,
    #[serde(default)]
    cash_position: Pct,
    #[serde(default)]
    stock_position: Pct,
    #[serde(default)]
    bond_position: Pct,
    #[serde(default)]
    other_position: Pct,
    #[serde(default)]
    preferred_position: Pct,
    #[serde(default)]
    convertible_position: Pct,
    #[serde(default)]
    holdings: Option<Vec<Holding>>,
    #[serde(default)]
    equity_holdings: Option<EquityHoldings>,
    #[serde(default)]
    bond_holdings: Option<BondHoldings>,
    #[serde(default)]
    bond_ratings: Option<Vec<BondRatingDTO>>,
    #[serde(default)]
    sector_weightings: Option<Vec<SectorWeightingDTO>>,
}

impl From<TopHoldingsDTO> for TopHoldings {
    fn from(d: TopHoldingsDTO) -> Self {
        init!(TopHoldings {
            max_age: d.max_age,
            cash_position: d.cash_position,
            stock_position: d.stock_position,
            bond_position: d.bond_position,
            other_position: d.other_position,
            preferred_position: d.preferred_position,
            convertible_position: d.convertible_position,
            holdings: d.holdings,
            equity_holdings: d.equity_holdings,
            bond_holdings: d.bond_holdings,
            bond_ratings: d
                .bond_ratings
                .map(|r| r.into_iter().map(Into::into).collect()),
            sector_weightings: d.sector_weightings.map(|w| {
                let weightings: Vec<SectorWeighting> = w.into_iter().map(Into::into).collect();
                SectorWeighting::flatten(&weightings)
            }),
        })
    }
}

/// One `bondRatings` entry.
#[derive(Debug, Deserialize)]
struct BondRatingDTO {
    #[serde(default)]
    us_government: Pct,
    #[serde(default)]
    aaa: Pct,
    #[serde(default)]
    aa: Pct,
    #[serde(default)]
    a: Pct,
    #[serde(default)]
    bbb: Pct,
    #[serde(default)]
    bb: Pct,
    #[serde(default)]
    b: Pct,
    #[serde(default)]
    below_b: Pct,
    #[serde(default)]
    not_rated: Pct,
    #[serde(default)]
    other: Pct,
}

impl From<BondRatingDTO> for BondRating {
    fn from(d: BondRatingDTO) -> Self {
        init!(BondRating {
            us_government: d.us_government,
            aaa: d.aaa,
            aa: d.aa,
            a: d.a,
            bbb: d.bbb,
            bb: d.bb,
            b: d.b,
            below_b: d.below_b,
            not_rated: d.not_rated,
            other: d.other,
        })
    }
}

/// One `sectorWeightings` entry.
#[derive(Debug, Deserialize)]
struct SectorWeightingDTO {
    #[serde(default)]
    realestate: Pct,
    #[serde(default)]
    consumer_cyclical: Pct,
    #[serde(default)]
    basic_materials: Pct,
    #[serde(default)]
    consumer_defensive: Pct,
    #[serde(default)]
    technology: Pct,
    #[serde(default)]
    communication_services: Pct,
    #[serde(default)]
    financial_services: Pct,
    #[serde(default)]
    utilities: Pct,
    #[serde(default)]
    industrials: Pct,
    #[serde(default)]
    energy: Pct,
    #[serde(default)]
    healthcare: Pct,
}

impl From<SectorWeightingDTO> for SectorWeighting {
    fn from(d: SectorWeightingDTO) -> Self {
        init!(SectorWeighting {
            realestate: d.realestate,
            consumer_cyclical: d.consumer_cyclical,
            basic_materials: d.basic_materials,
            consumer_defensive: d.consumer_defensive,
            technology: d.technology,
            communication_services: d.communication_services,
            financial_services: d.financial_services,
            utilities: d.utilities,
            industrials: d.industrials,
            energy: d.energy,
            healthcare: d.healthcare,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_snake_case_single_key_entries() {
        let dto: TopHoldingsDTO = serde_json::from_value(serde_json::json!({
            "bondRatings": [
                {"us_government": {"raw": 0.5, "fmt": "50%"}},
                {"below_b": {"raw": 0.1, "fmt": "10%"}}
            ],
            "sectorWeightings": [
                {"consumer_cyclical": {"raw": 0.2, "fmt": "20%"}},
                {"technology": {"raw": 0.3, "fmt": "30%"}}
            ]
        }))
        .unwrap();
        let holdings = TopHoldings::from(dto);

        let ratings = holdings.bond_ratings.unwrap();
        assert!(ratings[0].us_government.is_some());
        assert!(ratings[1].below_b.is_some());
        let sectors = holdings.sector_weightings.unwrap();
        assert!(sectors.consumer_cyclical.is_some());
        assert!(sectors.technology.is_some());
    }
}

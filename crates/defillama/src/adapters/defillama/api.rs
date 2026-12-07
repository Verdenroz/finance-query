//! Public `defi` operations.

use finance_query_base::error::Result;
use finance_query_base::models::crypto::defi::{ChainTvl, StablecoinSupply};

/// Fetch aggregate total value locked for every chain, largest first.
pub async fn chains() -> Result<Vec<ChainTvl>> {
    super::chains().await
}

/// Fetch circulating supply for every tracked stablecoin, largest first.
///
/// Supplies are denominated in the coin's pegged asset — read `peg_type`
/// before summing across coins pegged to different currencies.
pub async fn stablecoins() -> Result<Vec<StablecoinSupply>> {
    super::stablecoins().await
}

use super::Candle;
use serde::{Deserialize, Serialize};
use std::ops::Deref;

/// One day's OHLCV bar for every ticker of a market, as returned by
/// [`Market::grouped_daily`](crate::Market::grouped_daily) and its crypto and
/// forex variants.
///
/// Acts like a `Vec<(String, Candle)>` of ticker and bar for iteration and
/// indexing, and adds `.to_dataframe()` when the `dataframe` feature is enabled.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
#[non_exhaustive]
pub struct GroupedBars(pub Vec<(String, Candle)>);

impl Deref for GroupedBars {
    type Target = Vec<(String, Candle)>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl IntoIterator for GroupedBars {
    type Item = (String, Candle);
    type IntoIter = std::vec::IntoIter<(String, Candle)>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

#[cfg(feature = "dataframe")]
impl GroupedBars {
    /// Converts the bars to a polars DataFrame, one row per ticker.
    ///
    /// Columns are `symbol` followed by the columns of `Candle::vec_to_dataframe`.
    /// Rows follow the provider's order.
    pub fn to_dataframe(&self) -> ::polars::prelude::PolarsResult<::polars::prelude::DataFrame> {
        use ::polars::prelude::{DataFrame, NamedFrom, Series};

        let rows: Vec<Option<&Candle>> = self.0.iter().map(|(_, candle)| Some(candle)).collect();
        let mut frame = DataFrame::new_infer_height(
            <Candle as crate::__dataframe::Columns>::columns(&rows, ""),
        )?;
        let symbols: Vec<&str> = self.0.iter().map(|(symbol, _)| symbol.as_str()).collect();
        frame.insert_column(0, Series::new("symbol".into(), symbols).into())?;
        Ok(frame)
    }
}

//! Lossless stock-bar download requests.

use crate::{FinanceError, Interval, PriceAdjustment, Result};
use serde::{Deserialize, Serialize};

/// Sort direction for bar and listing downloads.
///
/// The `alias`es mirror the spellings [`FromStr`](std::str::FromStr) accepts, so
/// deserializing a request body takes the same spellings parsing does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum SortType {
    /// Sort ascending (smallest first): `"ASC"`
    #[serde(rename = "ASC", alias = "asc", alias = "ascending")]
    Asc,
    /// Sort descending (largest first): `"DESC"`
    #[default]
    #[serde(rename = "DESC", alias = "desc", alias = "descending")]
    Desc,
}

impl std::str::FromStr for SortType {
    type Err = finance_query_types::ParseEnumError;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "asc" | "ascending" => Ok(SortType::Asc),
            "desc" | "descending" => Ok(SortType::Desc),
            _ => Err(finance_query_types::ParseEnumError::new("SortType", s)),
        }
    }
}

/// A bounded minute or daily bar request.
#[derive(Debug, Clone)]
pub struct StockBarsRequest {
    #[doc(hidden)]
    pub symbol: String,
    #[doc(hidden)]
    pub from: String,
    #[doc(hidden)]
    pub to: String,
    #[doc(hidden)]
    pub timespan: String,
    pub(crate) adjustment: PriceAdjustment,
    #[doc(hidden)]
    pub sort: SortType,
    #[doc(hidden)]
    pub limit: u32,
}

impl StockBarsRequest {
    /// Set inclusive date bounds and the adjustment policy. Currently supports
    /// OneMinute and OneDay. Bars are oldest first unless [`with_sort`](Self::with_sort) says otherwise.
    pub fn new(
        symbol: &str,
        from: &str,
        to: &str,
        interval: Interval,
        adjustment: PriceAdjustment,
    ) -> Result<Self> {
        super::stock_listing::date(from)?;
        super::stock_listing::date(to)?;
        if symbol.trim().is_empty() || symbol == "." || symbol == ".." || from > to {
            return Err(FinanceError::InvalidParameter {
                param: "stock_bars".into(),
                reason: "symbol and ordered date bounds are required".into(),
            });
        }
        let timespan = match interval {
            Interval::OneMinute => "minute",
            Interval::OneDay => "day",
            _ => {
                return Err(FinanceError::InvalidParameter {
                    param: "interval".into(),
                    reason: "stock pages support OneMinute and OneDay".into(),
                });
            }
        };
        Ok(Self {
            symbol: symbol.into(),
            from: from.into(),
            to: to.into(),
            timespan: timespan.into(),
            adjustment,
            sort: SortType::Asc,
            limit: 50_000,
        })
    }

    /// Select oldest-first ([`SortType::Asc`]) or newest-first order.
    pub fn with_sort(mut self, order: SortType) -> Self {
        self.sort = order;
        self
    }
    /// Set the provider page size in 1–50000.
    pub fn with_page_size(mut self, limit: u32) -> Result<Self> {
        if !(1..=50_000).contains(&limit) {
            return Err(FinanceError::InvalidParameter {
                param: "page_size".into(),
                reason: "expected 1..=50000".into(),
            });
        }
        self.limit = limit;
        Ok(self)
    }

    /// Requested symbol.
    pub fn symbol(&self) -> &str {
        &self.symbol
    }

    /// First date of the range (`YYYY-MM-DD`), inclusive.
    pub fn from(&self) -> &str {
        &self.from
    }

    /// Last date of the range (`YYYY-MM-DD`), inclusive.
    pub fn to(&self) -> &str {
        &self.to
    }

    /// Bar interval: [`Interval::OneMinute`] or [`Interval::OneDay`].
    pub fn interval(&self) -> Interval {
        if self.timespan == "minute" {
            Interval::OneMinute
        } else {
            Interval::OneDay
        }
    }

    /// Requested price adjustment.
    pub fn adjustment(&self) -> PriceAdjustment {
        self.adjustment
    }

    /// Requested bar order.
    pub fn sort(&self) -> SortType {
        self.sort
    }

    /// Maximum bars per provider page.
    pub fn page_size(&self) -> u32 {
        self.limit
    }

    #[cfg(any(feature = "massive", feature = "fmp"))]
    #[doc(hidden)]
    pub fn split_adjusted(&self) -> bool {
        self.adjustment == PriceAdjustment::SplitAdjusted
    }

    #[doc(hidden)]
    pub fn sort_param(&self) -> &'static str {
        match self.sort {
            SortType::Asc => "asc",
            SortType::Desc => "desc",
        }
    }

    /// The fields a continuation must match. Changing them requires a new cursor version.
    pub(crate) fn cursor_identity(&self) -> String {
        let adjustment = match self.adjustment {
            PriceAdjustment::Unadjusted => "unadjusted",
            PriceAdjustment::SplitAdjusted => "split",
        };
        serde_json::json!([
            self.symbol,
            self.from,
            self.to,
            self.timespan,
            adjustment,
            self.sort_param(),
            self.limit
        ])
        .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_identity_is_pinned_to_the_query_fields() {
        let request = StockBarsRequest::new(
            "AAPL",
            "2020-01-02",
            "2020-01-03",
            Interval::OneDay,
            PriceAdjustment::Unadjusted,
        )
        .unwrap();
        assert_eq!(
            request.cursor_identity(),
            r#"["AAPL","2020-01-02","2020-01-03","day","unadjusted","asc",50000]"#
        );
        let changed = request
            .with_sort(SortType::Desc)
            .with_page_size(10)
            .unwrap();
        assert_eq!(
            changed.cursor_identity(),
            r#"["AAPL","2020-01-02","2020-01-03","day","unadjusted","desc",10]"#
        );
    }
}

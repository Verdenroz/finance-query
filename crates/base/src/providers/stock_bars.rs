//! Lossless stock-bar download requests.

use chrono::NaiveDate;

use crate::models::discovery::screeners::SortOrder;
use crate::{FinanceError, Interval, PriceAdjustment, Result};

/// A bounded minute or daily bar request.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct StockBarsRequest {
    symbol: String,
    from: NaiveDate,
    to: NaiveDate,
    interval: Interval,
    adjustment: PriceAdjustment,
    sort: SortOrder,
    page_size: u32,
}

impl StockBarsRequest {
    /// Set inclusive date bounds and the adjustment policy. Currently supports
    /// OneMinute and OneDay. Bars are oldest first unless [`with_sort`](Self::with_sort) says otherwise.
    pub fn new(
        symbol: &str,
        from: NaiveDate,
        to: NaiveDate,
        interval: Interval,
        adjustment: PriceAdjustment,
    ) -> Result<Self> {
        if symbol.trim().is_empty() || symbol == "." || symbol == ".." || from > to {
            return Err(FinanceError::invalid_parameter(
                "stock_bars",
                "symbol and ordered date bounds are required",
            ));
        }
        if !matches!(interval, Interval::OneMinute | Interval::OneDay) {
            return Err(FinanceError::invalid_parameter(
                "interval",
                "stock pages support OneMinute and OneDay",
            ));
        }
        Ok(Self {
            symbol: symbol.into(),
            from,
            to,
            interval,
            adjustment,
            sort: SortOrder::Ascending,
            page_size: 50_000,
        })
    }

    /// Select oldest-first ([`SortOrder::Ascending`]) or newest-first order.
    pub fn with_sort(mut self, order: SortOrder) -> Self {
        self.sort = order;
        self
    }
    /// Set the provider page size in 1 to 50000.
    pub fn with_page_size(mut self, page_size: u32) -> Result<Self> {
        if !(1..=50_000).contains(&page_size) {
            return Err(FinanceError::invalid_parameter(
                "page_size",
                "expected 1..=50000",
            ));
        }
        self.page_size = page_size;
        Ok(self)
    }

    /// Requested symbol.
    pub fn symbol(&self) -> &str {
        &self.symbol
    }

    /// First date of the range, inclusive.
    pub fn from(&self) -> NaiveDate {
        self.from
    }

    /// Last date of the range, inclusive.
    pub fn to(&self) -> NaiveDate {
        self.to
    }

    /// Bar interval: [`Interval::OneMinute`] or [`Interval::OneDay`].
    pub fn interval(&self) -> Interval {
        self.interval
    }

    /// Requested price adjustment.
    pub fn adjustment(&self) -> PriceAdjustment {
        self.adjustment
    }

    /// Requested bar order.
    pub fn sort(&self) -> SortOrder {
        self.sort
    }

    /// Maximum bars per provider page.
    pub fn page_size(&self) -> u32 {
        self.page_size
    }

    #[cfg(any(feature = "massive", feature = "fmp"))]
    #[doc(hidden)]
    pub fn split_adjusted(&self) -> bool {
        self.adjustment == PriceAdjustment::SplitAdjusted
    }

    #[doc(hidden)]
    pub fn sort_param(&self) -> &'static str {
        match self.sort {
            SortOrder::Ascending => "asc",
            SortOrder::Descending => "desc",
        }
    }

    /// The fields a continuation must match. Changing them requires a new cursor version.
    pub(crate) fn cursor_identity(&self) -> String {
        let adjustment = match self.adjustment {
            PriceAdjustment::Unadjusted => "unadjusted",
            PriceAdjustment::SplitAdjusted => "split",
        };
        let timespan = match self.interval {
            Interval::OneMinute => "minute",
            _ => "day",
        };
        serde_json::json!([
            self.symbol,
            self.from,
            self.to,
            timespan,
            adjustment,
            self.sort_param(),
            self.page_size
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
            NaiveDate::from_ymd_opt(2020, 1, 2).unwrap(),
            NaiveDate::from_ymd_opt(2020, 1, 3).unwrap(),
            Interval::OneDay,
            PriceAdjustment::Unadjusted,
        )
        .unwrap();
        assert_eq!(
            request.cursor_identity(),
            r#"["AAPL","2020-01-02","2020-01-03","day","unadjusted","asc",50000]"#
        );
        let changed = request
            .with_sort(SortOrder::Descending)
            .with_page_size(10)
            .unwrap();
        assert_eq!(
            changed.cursor_identity(),
            r#"["AAPL","2020-01-02","2020-01-03","day","unadjusted","desc",10]"#
        );
    }

    #[test]
    fn page_size_outside_the_provider_range_is_rejected() {
        let request = StockBarsRequest::new(
            "AAPL",
            NaiveDate::from_ymd_opt(2020, 1, 2).unwrap(),
            NaiveDate::from_ymd_opt(2020, 1, 3).unwrap(),
            Interval::OneMinute,
            PriceAdjustment::Unadjusted,
        )
        .unwrap();
        assert!(request.clone().with_page_size(0).is_err());
        assert!(request.with_page_size(50_001).is_err());
    }
}

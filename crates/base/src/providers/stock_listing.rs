//! Historical stock-directory requests.

use chrono::NaiveDate;

use crate::{FinanceError, Result};

pub fn date(value: &str) -> Result<()> {
    if chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .is_ok_and(|d| d.format("%Y-%m-%d").to_string() == value)
    {
        Ok(())
    } else {
        Err(FinanceError::invalid_parameter(
            "date",
            "expected a valid YYYY-MM-DD date",
        ))
    }
}

/// Whether a stock directory request asks for active or delisted stocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ListingStatus {
    /// Stocks listed on the snapshot date.
    Active,
    /// Stocks no longer listed on the snapshot date.
    Delisted,
}

/// A stock directory snapshot; independent of free-text search.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct StockListingRequest {
    as_of: NaiveDate,
    status: ListingStatus,
    stock_type: Option<String>,
    locale: String,
    page_size: u32,
}

impl StockListingRequest {
    /// Request active or delisted stocks on an inclusive calendar date.
    pub fn new(as_of: NaiveDate, status: ListingStatus) -> Self {
        Self {
            as_of,
            status,
            stock_type: None,
            locale: "us".into(),
            page_size: 1000,
        }
    }

    /// Filter by a provider stock-type code, such as CS or ADRC.
    pub fn with_stock_type(mut self, code: impl Into<String>) -> Self {
        self.stock_type = Some(code.into());
        self
    }

    /// Select a market locale. Defaults to us.
    pub fn with_locale(mut self, locale: impl Into<String>) -> Self {
        self.locale = locale.into();
        self
    }

    /// Limit a page to 1 to 1000 directory entries.
    pub fn with_page_size(mut self, page_size: u32) -> Result<Self> {
        if !(1..=1000).contains(&page_size) {
            return Err(FinanceError::invalid_parameter(
                "page_size",
                "expected 1..=1000",
            ));
        }
        self.page_size = page_size;
        Ok(self)
    }

    /// Snapshot date.
    pub fn as_of(&self) -> NaiveDate {
        self.as_of
    }

    /// Whether active or delisted stocks are requested.
    pub fn status(&self) -> ListingStatus {
        self.status
    }

    /// Stock-type filter, if any.
    pub fn stock_type(&self) -> Option<&str> {
        self.stock_type.as_deref()
    }

    /// Requested market locale.
    pub fn locale(&self) -> &str {
        &self.locale
    }

    /// Maximum entries per provider page.
    pub fn page_size(&self) -> u32 {
        self.page_size
    }

    /// The fields a continuation must match. Changing them requires a new cursor version.
    pub(crate) fn cursor_identity(&self) -> String {
        serde_json::json!([
            self.as_of,
            self.status == ListingStatus::Active,
            self.stock_type,
            self.locale,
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
        let request = StockListingRequest::new(
            NaiveDate::from_ymd_opt(2020, 1, 2).unwrap(),
            ListingStatus::Delisted,
        )
        .with_stock_type("CS")
        .with_page_size(2)
        .unwrap();
        assert_eq!(
            request.cursor_identity(),
            r#"["2020-01-02",false,"CS","us",2]"#
        );
    }

    #[test]
    fn page_size_outside_the_provider_range_is_rejected() {
        let request = StockListingRequest::new(
            NaiveDate::from_ymd_opt(2020, 1, 2).unwrap(),
            ListingStatus::Active,
        );
        assert!(request.clone().with_page_size(0).is_err());
        assert!(request.with_page_size(1001).is_err());
    }
}

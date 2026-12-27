//! The Congress adapter for finance-query. Internal: depend on `finance-query` instead.

macro_rules! log_target {
    () => {
        ::const_format::str_replace!(module_path!(), "finance_query_congress", "finance_query")
    };
}

pub mod adapters {
    #[cfg(feature = "house")]
    pub mod housetrades;
    #[cfg(feature = "senate")]
    pub mod senatetrades;

    /// Whether a disclosed ticker names the requested symbol. Disclosures write
    /// share classes as `BRK.B` where quote symbols use `BRK-B`.
    #[cfg(any(feature = "house", feature = "senate"))]
    pub(crate) fn same_ticker(disclosed: &str, requested: &str) -> bool {
        let class_dot = |c: char| {
            if c == '-' {
                '.'
            } else {
                c.to_ascii_uppercase()
            }
        };
        disclosed.len() == requested.len()
            && disclosed
                .chars()
                .map(class_dot)
                .eq(requested.chars().map(class_dot))
    }

    /// Flatten per-filing results, skipping filings that failed to load.
    /// Fails with the first error only when every filing failed.
    #[cfg(any(feature = "house", feature = "senate"))]
    pub(crate) fn keep_successes(
        chamber: &str,
        results: Vec<
            finance_query_base::error::Result<
                Vec<finance_query_base::models::filings::CongressionalTrade>,
            >,
        >,
    ) -> finance_query_base::error::Result<
        Vec<finance_query_base::models::filings::CongressionalTrade>,
    > {
        let mut first_error = None;
        let mut succeeded = results.is_empty();
        let mut trades = Vec::new();
        for result in results {
            match result {
                Ok(rows) => {
                    succeeded = true;
                    trades.extend(rows);
                }
                Err(e) => {
                    tracing::warn!(target: log_target!(), "{chamber} PTR download failed: {e}");
                    first_error.get_or_insert(e);
                }
            }
        }
        match first_error {
            Some(e) if !succeeded => Err(e),
            _ => Ok(trades),
        }
    }

    #[cfg(all(test, any(feature = "house", feature = "senate")))]
    mod tests {
        use finance_query_base::error::{FinanceError, Result};
        use finance_query_base::models::filings::CongressionalTrade;

        fn download_failed() -> Result<Vec<CongressionalTrade>> {
            Err(FinanceError::rate_limited(None))
        }

        #[test]
        fn every_filing_failing_to_download_is_an_error() {
            assert!(
                super::keep_successes("House", vec![download_failed(), download_failed()]).is_err()
            );
        }

        #[test]
        fn filings_that_downloaded_are_kept_beside_failed_ones() {
            let trades = super::keep_successes(
                "House",
                vec![download_failed(), Ok(vec![CongressionalTrade::default()])],
            )
            .unwrap();
            assert_eq!(trades.len(), 1);
        }

        #[test]
        fn a_share_class_matches_in_either_spelling() {
            assert!(super::same_ticker("BRK.B", "brk-b"));
            assert!(super::same_ticker("BRK.B", "BRK.B"));
            assert!(!super::same_ticker("BRK.B", "BRK"));
            assert!(!super::same_ticker("BRKB", "BRK-B"));
        }
    }
}

pub mod providers {
    #[cfg(any(feature = "house", feature = "senate"))]
    pub mod congresstrades;
}

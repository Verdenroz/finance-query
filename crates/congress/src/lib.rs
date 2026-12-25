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

    #[cfg(all(test, any(feature = "house", feature = "senate")))]
    mod tests {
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

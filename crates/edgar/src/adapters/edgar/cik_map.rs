//! Ticker-to-CIK lookup over SEC's ticker reference file.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use tokio::sync::RwLock;

/// The process-wide cache shared by every client.
pub(super) type CikCache = Arc<RwLock<Option<CikMap>>>;

/// SEC adds listings daily, so a miss against an older copy refetches it.
const MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

/// SEC spells share classes with a dash (`BRK-B`); callers also write `BRK.B`,
/// `BRK/B` or `BRKB`.
pub(super) struct CikMap {
    ciks: HashMap<String, u64>,
    pub(super) loaded_at: SystemTime,
}

impl CikMap {
    pub(super) fn new(
        entries: impl IntoIterator<Item = (String, u64)>,
        loaded_at: SystemTime,
    ) -> Self {
        let exact: HashMap<String, u64> = entries
            .into_iter()
            .map(|(ticker, cik)| (ticker.to_uppercase(), cik))
            .collect();
        let mut compact: HashMap<String, Option<u64>> = HashMap::new();
        for (ticker, &cik) in &exact {
            let slot = compact.entry(compact_ticker(ticker)).or_insert(Some(cik));
            if *slot != Some(cik) {
                *slot = None;
            }
        }
        let unambiguous: Vec<(String, u64)> = compact
            .into_iter()
            .filter(|(key, _)| !exact.contains_key(key))
            .filter_map(|(key, cik)| cik.map(|cik| (key, cik)))
            .collect();
        let mut ciks = exact;
        ciks.extend(unambiguous);
        Self { ciks, loaded_at }
    }

    pub(super) fn get(&self, symbol: &str) -> Option<u64> {
        let upper = symbol.trim().to_uppercase();
        let dashed = upper.replace(['.', '/'], "-");
        self.ciks
            .get(&upper)
            .or_else(|| self.ciks.get(&dashed))
            .or_else(|| self.ciks.get(&compact_ticker(&upper)))
            .copied()
    }

    pub(super) fn is_stale(&self) -> bool {
        self.loaded_at.elapsed().is_ok_and(|age| age >= MAX_AGE)
    }

    pub(super) fn len(&self) -> usize {
        self.ciks.len()
    }
}

fn compact_ticker(ticker: &str) -> String {
    ticker
        .chars()
        .filter(|c| !matches!(c, '-' | '.' | '/'))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(entries: &[(&str, u64)]) -> CikMap {
        CikMap::new(
            entries.iter().map(|(t, c)| (t.to_string(), *c)),
            SystemTime::now(),
        )
    }

    #[test]
    fn share_class_spellings_resolve_to_the_dashed_ticker() {
        let ciks = map(&[("BRK-B", 1067983), ("BRK-A", 1067983), ("AAPL", 320193)]);
        for symbol in ["BRK-B", "BRK.B", "brk.b", "BRK/B", "BRKB"] {
            assert_eq!(ciks.get(symbol), Some(1067983), "{symbol}");
        }
        assert_eq!(ciks.get("aapl"), Some(320193));
        assert_eq!(ciks.get("BRKC"), None);
    }

    #[test]
    fn an_exact_ticker_wins_over_a_compacted_one() {
        let ciks = map(&[("BC-PC", 1), ("BCPC", 2)]);
        assert_eq!(ciks.get("BCPC"), Some(2));
        assert_eq!(ciks.get("BC.PC"), Some(1));
    }

    #[test]
    fn an_ambiguous_compacted_ticker_resolves_to_nothing() {
        let ciks = map(&[("AB-C", 1), ("A-BC", 2)]);
        assert_eq!(ciks.get("ABC"), None);
        assert_eq!(ciks.get("A.BC"), Some(2));
    }

    #[test]
    fn a_day_old_map_is_stale() {
        let fresh = map(&[]);
        let old = CikMap::new([], SystemTime::now() - MAX_AGE);
        assert!(!fresh.is_stale());
        assert!(old.is_stale());
    }
}

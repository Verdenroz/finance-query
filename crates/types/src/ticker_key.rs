use std::borrow::Cow;

/// The form a ticker is keyed under when its case must not matter.
///
/// ASCII case folds to upper, so `aapl` and `AAPL` share a key. A
/// preferred-share ticker (an uppercase root, a lowercase `p`, then an
/// optional uppercase series, as in `TpC`) keeps its case, since `TpC` and
/// `TPC` name different securities.
pub fn ticker_key(symbol: &str) -> Cow<'_, str> {
    if is_preferred_share(symbol) || !symbol.bytes().any(|b| b.is_ascii_lowercase()) {
        Cow::Borrowed(symbol)
    } else {
        Cow::Owned(symbol.to_ascii_uppercase())
    }
}

fn is_preferred_share(symbol: &str) -> bool {
    preferred_share(symbol).is_some()
}

/// The root and series of a preferred-share ticker: `TpC` is `("T", "C")`,
/// `ABRp` is `("ABR", "")`. `None` for any other symbol.
#[doc(hidden)]
pub fn preferred_share(symbol: &str) -> Option<(&str, &str)> {
    symbol.split_once('p').filter(|(root, series)| {
        !root.is_empty()
            && root.bytes().all(|b| b.is_ascii_uppercase())
            && series.bytes().all(|b| b.is_ascii_uppercase())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_folds_except_for_a_preferred_share() {
        for (symbol, key) in [
            ("aapl", "AAPL"),
            ("Aapl", "AAPL"),
            ("AAPL", "AAPL"),
            ("brk.b", "BRK.B"),
            ("TpC", "TpC"),
            ("ABRp", "ABRp"),
            ("tpc", "TPC"),
            ("TPC", "TPC"),
            ("pABR", "PABR"),
        ] {
            assert_eq!(ticker_key(symbol), key, "{symbol}");
        }
    }
}

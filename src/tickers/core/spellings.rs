//! One upstream request for symbols that differ only by ASCII case.

use crate::tickers::{SymbolError, SymbolMap};
use finance_query_types::ticker_key;
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

/// A symbol hashed and compared by its [`ticker_key`]: ASCII case aside,
/// except that a preferred share (`TpC`) stays apart from `TPC`.
#[derive(Clone, Copy)]
pub(super) struct SameTicker<'a>(pub(super) &'a str);

impl std::hash::Hash for SameTicker<'_> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        state.write(ticker_key(self.0).as_bytes());
        state.write_u8(0xff);
    }
}

impl PartialEq for SameTicker<'_> {
    fn eq(&self, other: &Self) -> bool {
        ticker_key(self.0) == ticker_key(other.0)
    }
}

impl Eq for SameTicker<'_> {}

/// `requested` itself when it is among `own`, else the entry of `own` with the
/// same [`ticker_key`].
pub(super) fn own_spelling<'a, S: AsRef<str>>(own: &'a [S], requested: &str) -> Option<&'a str> {
    let own = || own.iter().map(AsRef::as_ref);
    own()
        .find(|own| *own == requested)
        .or_else(|| own().find(|own| SameTicker(own) == SameTicker(requested)))
}

/// [`own_spelling`], else [`caseless_spelling`]: the entry of `own` an upstream
/// echo answers.
pub(super) fn echoed_spelling<'a, S: AsRef<str>>(own: &'a [S], echo: &str) -> Option<&'a str> {
    own_spelling(own, echo).or_else(|| caseless_spelling(own, echo))
}

/// The first entry of `own` equal to `echo` ignoring ASCII case. Yahoo echoes
/// a preferred-shaped spelling such as `AApL` case-folded, as `AAPL`.
pub(super) fn caseless_spelling<'a, S: AsRef<str>>(own: &'a [S], echo: &str) -> Option<&'a str> {
    own.iter()
        .map(AsRef::as_ref)
        .find(|own| own.eq_ignore_ascii_case(echo))
}

/// The spelling requested upstream for each symbol.
pub(super) type Spellings<'a> = HashMap<SameTicker<'a>, &'a str>;

pub(super) fn spellings(symbols: &[Arc<str>]) -> Spellings<'_> {
    symbols
        .iter()
        .map(|symbol| (SameTicker(symbol), &**symbol))
        .collect()
}

/// `symbols` without the spellings that are not requested upstream.
pub(super) fn distinct<'a>(
    symbols: &'a [Arc<str>],
    spellings: &Spellings<'_>,
) -> Cow<'a, [Arc<str>]> {
    if spellings.len() == symbols.len() {
        return Cow::Borrowed(symbols);
    }
    symbols
        .iter()
        .filter(|symbol| spellings[&SameTicker(symbol)] == &***symbol)
        .cloned()
        .collect()
}

/// Copies each requested spelling's value or error to the other spellings.
pub(super) fn answer_other_spellings<V: Clone>(
    symbols: &[Arc<str>],
    spellings: &Spellings<'_>,
    values: &mut SymbolMap<V>,
    errors: &mut SymbolMap<SymbolError>,
) {
    if spellings.len() == symbols.len() {
        return;
    }
    for symbol in symbols {
        let requested = spellings[&SameTicker(symbol)];
        if requested == &**symbol {
            continue;
        }
        if let Some(value) = values.get(requested).cloned() {
            values.insert(symbol.to_string(), value);
        } else if let Some(error) = errors.get(requested).cloned() {
            errors.insert(symbol.to_string(), error);
        }
    }
}

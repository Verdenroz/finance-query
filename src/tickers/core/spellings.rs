//! One upstream request for symbols that differ only by ASCII case.

use crate::tickers::{SymbolError, SymbolMap};
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

/// A symbol hashed and compared without regard to ASCII case.
#[derive(Clone, Copy)]
pub(super) struct AsciiCaseless<'a>(pub(super) &'a str);

impl std::hash::Hash for AsciiCaseless<'_> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        for byte in self.0.bytes() {
            state.write_u8(byte.to_ascii_uppercase());
        }
        state.write_u8(0xff);
    }
}

impl PartialEq for AsciiCaseless<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.0.eq_ignore_ascii_case(other.0)
    }
}

impl Eq for AsciiCaseless<'_> {}

/// The spelling requested upstream for each symbol.
pub(super) type Spellings<'a> = HashMap<AsciiCaseless<'a>, &'a str>;

pub(super) fn spellings(symbols: &[Arc<str>]) -> Spellings<'_> {
    symbols
        .iter()
        .map(|symbol| (AsciiCaseless(symbol), &**symbol))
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
        .filter(|symbol| spellings[&AsciiCaseless(symbol)] == &***symbol)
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
        let requested = spellings[&AsciiCaseless(symbol)];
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

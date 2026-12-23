//! FILINGS capability endpoints layered on the EDGAR client.
//!
//! The submissions / company-facts / filing-index calls predate this directory
//! and still live in the parent module; new routed operations land here.

mod batch;
pub mod daily_index;
pub mod employee_count;
pub mod executive_compensation;
#[cfg(feature = "secftd")]
pub mod fails_to_deliver;
pub mod full_text;
mod headings;
pub mod history;
pub mod insider;
pub(crate) mod latest;
pub mod press_releases;
pub mod sections;
pub mod thirteen_f;
pub(crate) mod xml;

use std::borrow::Cow;

/// Text SEC serves as UTF-8 or, in older files and its feed, as ISO-8859-1.
fn latin_or_utf8(body: &[u8]) -> Cow<'_, str> {
    match std::str::from_utf8(body) {
        Ok(text) => Cow::Borrowed(text),
        Err(_) => Cow::Owned(body.iter().map(|&byte| char::from(byte)).collect()),
    }
}

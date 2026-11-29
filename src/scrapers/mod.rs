//! Web scrapers for financial data.
//!
//! This module contains scrapers for sources that don't provide official APIs.

pub mod html;
pub(crate) mod stockanalysis;
pub(crate) mod yahoo_earnings;
pub(crate) mod yahoo_exchanges;

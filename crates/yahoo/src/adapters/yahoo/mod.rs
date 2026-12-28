//! Yahoo Finance API adapter.
//!
//! The canonical data source. Organized by capability:
//! QUOTE, CHART, FUNDAMENTALS, CORPORATE, OPTIONS, MARKET, DISCOVERY.

pub(crate) mod auth;
pub mod client;
pub(crate) mod common;
pub(crate) mod endpoints;
pub mod session;
pub mod wire;

// Capability-mapped endpoint modules
pub(crate) mod chart; // CHART
pub mod corporate; // CORPORATE
pub mod discovery;
pub(crate) mod fundamentals; // FUNDAMENTALS
pub mod market; // MARKET
pub(crate) mod options; // OPTIONS
pub mod quote; // QUOTE // DISCOVERY

pub use common::validate_symbol;

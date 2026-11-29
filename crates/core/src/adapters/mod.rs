//! Adapters for the sources that stay in the core crate (Yahoo, EDGAR, FRED) and the
//! helpers every adapter shares.

pub mod common;
pub mod keys;
pub mod singleton;

/// FRED economic data API (requires `fred` feature).
#[cfg(feature = "fred")]
pub mod fred;

/// SEC EDGAR API client (always available, requires init with contact email).
pub mod edgar;

/// Yahoo Finance API endpoints (always available — the canonical data source).
pub mod yahoo;

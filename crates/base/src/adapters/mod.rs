//! Adapters for the sources that stay in the core crate (EDGAR) and the
//! helpers every adapter shares.

pub mod common;
pub mod keys;
pub mod singleton;

/// SEC EDGAR API client (always available, requires init with contact email).
pub mod edgar;

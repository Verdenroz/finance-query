//! The provider kit: parsing helpers, API-key scoping and per-provider global
//! init shared by every provider crate. No provider adapter lives in this crate.

pub mod common;
pub mod keys;
pub mod singleton;

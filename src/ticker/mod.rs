//! Symbol-specific and market-level query handles.

mod core;
mod macros;
pub(crate) use core::calendar_window;
pub use core::{Ticker, TickerBuilder};

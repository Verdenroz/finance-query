//! Symbol-specific and market-level query handles.

mod core;
mod macros;
pub use core::{Ticker, TickerBuilder};
pub(crate) use core::{calendar_window, check_connection_setters, lists_no_options, retriable};

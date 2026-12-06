//! Real-time price streaming: the shared reconnecting stream machinery and the
//! public update types.

mod alerts;
mod batch;
#[cfg(feature = "massive")]
pub(crate) mod book;
#[cfg(all(test, feature = "dataframe"))]
mod dataframe_tests;
pub(crate) mod handle;
mod news;
#[cfg(feature = "massive")]
pub(crate) mod options;
pub(crate) mod source;
mod subscription;
#[cfg(feature = "massive")]
pub(crate) mod trades;
pub(crate) mod update;

pub use alerts::{
    AlertCondition, AlertConditionKind, AlertEvaluator, AlertEvent, AlertExt, AlertRule,
    AlertStream,
};
pub use batch::{Batched, StreamBatchExt};
#[cfg(feature = "massive")]
pub use book::{BookLevel, OrderBookUpdate};
pub use news::{NewsStream, NewsStreamBuilder};
#[cfg(feature = "massive")]
pub use options::{Greeks, OptionContractUpdate};
pub use source::StreamResult;
#[cfg(feature = "massive")]
pub use trades::TradeTick;
pub use update::{MarketHoursType, OptionType, PriceUpdate, QuoteType};

//! Search models.

mod news;
mod options;
mod quote;
mod research;
mod response;
mod thumbnail;

pub use news::{SearchNews, SearchNewsList};
pub use options::SearchOptions;
pub use quote::{SearchQuote, SearchQuotes};
pub use research::{ResearchReport, ResearchReports};
pub use response::SearchResults;
pub use thumbnail::{NewsThumbnail, ThumbnailResolution};

#[cfg(all(test, feature = "dataframe"))]
mod dataframe_tests;

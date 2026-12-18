//! Resumable provider pages. Cursors contain no credentials.

use super::Operation;
use crate::{FinanceError, Provider, Result};

/// Bump whenever a request's cursor identity changes meaning, so older cursors are rejected.
const CURSOR_VERSION: u8 = 1;
use serde::{Deserialize, Serialize};

#[cfg(all(test, feature = "dataframe"))]
mod dataframe_tests;

/// One provider response, without collecting subsequent pages.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct ProviderPage<T> {
    /// Records returned on this page.
    pub items: Vec<T>,
    /// Persist with the records before requesting the next page.
    pub next: Option<PageCursor>,
    /// Provider that owns this page and its continuation.
    pub provider_id: Provider,
    /// Provider-reported result count, when supplied.
    pub results_count: Option<usize>,
    /// Response envelope fields the provider reported, when it reports any.
    pub metadata: Option<PageMetadata>,
}

/// Response envelope fields reported alongside a [`ProviderPage`].
///
/// Massive fills every field. FMP stock bars fill `reported_symbol` and
/// `adjusted`. Other providers leave [`ProviderPage::metadata`] as `None`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct PageMetadata {
    /// Provider request identifier.
    pub request_id: Option<String>,
    /// Provider query count; this need not equal the number of records.
    pub query_count: Option<usize>,
    /// Symbol reported by the response.
    pub reported_symbol: Option<String>,
    /// Adjustment reported by the response.
    pub adjusted: Option<bool>,
}

impl<T> ProviderPage<T> {
    /// A page from `provider_id`, with no response metadata. `next` is `None` on
    /// the last page; otherwise build it with [`PageCursor::continuation`].
    pub fn new(items: Vec<T>, provider_id: Provider, next: Option<PageCursor>) -> Self {
        Self {
            items,
            next,
            provider_id,
            results_count: None,
            metadata: None,
        }
    }
}

/// A serializable continuation bound to the original operation and request.
///
/// Treat persisted cursors as opaque values. Validation runs again when used.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PageCursor {
    pub(crate) version: u8,
    pub(crate) provider: Provider,
    pub(crate) operation: String,
    pub(crate) request: String,
    pub(crate) target: String,
}

impl std::fmt::Debug for PageCursor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PageCursor")
            .field("version", &self.version)
            .field("provider", &self.provider)
            .finish_non_exhaustive()
    }
}

impl PageCursor {
    /// Provider to which this continuation belongs.
    pub fn provider(&self) -> Provider {
        self.provider
    }

    /// A continuation for an adapter to return in [`ProviderPage::next`].
    ///
    /// `provider` must be the adapter's own id and `target` is whatever state the
    /// adapter needs to fetch the next page. The routing layer binds the cursor to
    /// the operation and request, and checks both before handing it back.
    pub fn continuation(provider: Provider, target: String) -> Self {
        Self {
            version: CURSOR_VERSION,
            provider,
            operation: String::new(),
            request: String::new(),
            target,
        }
    }

    /// The adapter state passed to [`continuation`](Self::continuation).
    pub fn target(&self) -> &str {
        &self.target
    }

    pub(crate) fn bind(&mut self, operation: Operation, request: &str) {
        self.operation = operation.as_str().into();
        self.request = request.into();
    }

    pub(crate) fn validate(&self, operation: Operation, request: &str) -> Result<()> {
        if self.version != CURSOR_VERSION
            || self.operation != operation.as_str()
            || self.request != request
        {
            return Err(FinanceError::invalid_parameter(
                "cursor",
                "cursor version, operation or request does not match",
            ));
        }
        Ok(())
    }
}

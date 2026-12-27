//! [`ProviderSet`]: the ordered adapters plus the routing table, and the
//! dispatch that walks them.

use std::sync::Arc;

use futures::stream::StreamExt;

use super::Extensions;
use super::adapter::ProviderAdapter;
use super::health::HealthTracker;
use super::retry::RetryPolicy;
use super::{Capability, Fetch, Provider, ProviderHealth, Routes};
use crate::error::{FinanceError, Result};

/// Not part of the stable API, no semver guarantees.
#[doc(hidden)]
pub struct ProviderSet {
    providers: Vec<Arc<dyn ProviderAdapter>>,
    extensions: Extensions,
    routes: Routes,
    /// Opt-in retry policy. `None` (the default) preserves the prior
    /// behavior exactly: a `RateLimited` error is treated like any
    /// other failure and dispatch moves straight to the next candidate.
    retry_policy: Option<RetryPolicy>,
    /// Keys scoped to this set, published for the duration of each dispatch
    /// so keyed adapters prefer them over the process-global singletons.
    api_keys: Arc<crate::kit::keys::KeyMap>,
    /// In-memory recent success/failure tracker, always active (cheap to
    /// maintain) and surfaced on request via [`ProviderSet::health`].
    health: HealthTracker,
}

impl std::fmt::Debug for ProviderSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderSet")
            .field(
                "providers",
                &self.providers.iter().map(|p| p.id()).collect::<Vec<_>>(),
            )
            .field("extensions", &self.extensions)
            .field("routes", &self.routes)
            .finish()
    }
}

impl ProviderSet {
    /// Assemble a set from adapters and a route table.
    ///
    /// Adapters are tried in the order the route for a capability names them.
    /// Not part of the stable API, no semver guarantees.
    #[doc(hidden)]
    pub fn new(providers: Vec<Arc<dyn ProviderAdapter>>, routes: Routes) -> Self {
        Self {
            providers,
            extensions: Extensions::new(),
            routes,
            retry_policy: None,
            api_keys: Arc::new(crate::kit::keys::KeyMap::new()),
            health: HealthTracker::new(),
        }
    }

    /// Attach the values provider factories shared with this set.
    #[doc(hidden)]
    pub fn with_extensions(mut self, extensions: Extensions) -> Self {
        self.extensions = extensions;
        self
    }

    /// The shared value of type `T` attached with [`with_extensions`](Self::with_extensions).
    #[doc(hidden)]
    pub fn extension<T: Send + Sync + 'static>(&self) -> Option<Arc<T>> {
        self.extensions.get::<T>()
    }

    /// Scope API keys to this set rather than the process-global singletons.
    #[doc(hidden)]
    pub fn with_api_keys(mut self, keys: crate::kit::keys::KeyMap) -> Self {
        self.api_keys = Arc::new(keys);
        self
    }

    /// Opt into [`RetryPolicy`]-driven retry of `RateLimited` errors.
    /// `None` (the default from [`new`](Self::new)) keeps a `RateLimited`
    /// error treated like any other failure.
    ///
    /// Not part of the stable API, no semver guarantees.
    #[doc(hidden)]
    pub fn with_retry_policy(mut self, policy: Option<RetryPolicy>) -> Self {
        self.retry_policy = policy;
        self
    }

    /// Snapshot recent health for every configured provider, in the order
    /// they were added (see `Providers::health`).
    ///
    /// Not part of the stable API, no semver guarantees.
    #[doc(hidden)]
    pub fn health(&self) -> Vec<ProviderHealth> {
        self.providers
            .iter()
            .map(|p| {
                let mut snapshot = self.health.snapshot(p.id());
                snapshot.requests_remaining_estimate = p.rate_limit_remaining();
                snapshot
            })
            .collect()
    }

    /// Returns the providers to use for a given capability, respecting any
    /// explicit route configured via `.route()`. When no route is configured,
    /// defaults to Yahoo for all capabilities, EDGAR then Yahoo for filings,
    /// and Yahoo then the local market calendar for calendars.
    fn candidates_for(&self, cap: Capability) -> Vec<&Arc<dyn ProviderAdapter>> {
        if let Some(route) = self.routes.map.get(&cap) {
            route
                .providers
                .iter()
                .filter_map(|id| self.providers.iter().find(|p| p.id() == *id))
                .collect()
        } else if cap == Capability::FILINGS {
            // Default: EDGAR (keyless SEC filings) first, then Yahoo
            let mut v: Vec<&Arc<dyn ProviderAdapter>> = self
                .providers
                .iter()
                .filter(|p| p.id() == Provider::Edgar)
                .collect();
            v.extend(self.providers.iter().filter(|p| p.id() == Provider::Yahoo));
            v
        } else if cap == Capability::CALENDAR {
            let mut v: Vec<&Arc<dyn ProviderAdapter>> = self
                .providers
                .iter()
                .filter(|p| p.id() == Provider::Yahoo)
                .collect();
            if !v.is_empty() {
                v.extend(
                    self.providers
                        .iter()
                        .filter(|p| p.id() == Provider::LocalMarketCalendar),
                );
            }
            v
        } else {
            // Default: Yahoo only
            self.providers
                .iter()
                .filter(|p| p.id() == Provider::Yahoo)
                .collect()
        }
    }

    fn no_provider(cap: Capability) -> FinanceError {
        FinanceError::no_provider_available(cap, cap.candidate_providers())
    }

    /// The error to report of `kept` and a later `next`. A retriable failure outranks
    /// a not-found, and a not-found outranks a key or plan problem; ties go to `next`.
    fn stronger(kept: Option<FinanceError>, next: FinanceError) -> FinanceError {
        fn rank(error: &FinanceError) -> u8 {
            match error {
                e if e.is_retriable() => 2,
                FinanceError::AuthenticationFailed { .. }
                | FinanceError::NotEntitled { .. }
                | FinanceError::ProviderNotConfigured { .. } => 0,
                _ => 1,
            }
        }
        match kept {
            Some(kept) if rank(&kept) > rank(&next) => kept,
            _ => next,
        }
    }

    /// Real provider failures outrank `NotSupported` (which just means "next
    /// candidate"), but when *every* candidate lacked the operation, surface
    /// the per-operation outcome instead of collapsing to a capability-level
    /// `NoProviderAvailable`: `NotSupported` when one candidate declined,
    /// `NoProviderSupports` naming every decliner when several did.
    fn finish_err(
        cap: Capability,
        last: Option<FinanceError>,
        mut unsupported: Vec<FinanceError>,
    ) -> FinanceError {
        if let Some(e) = last {
            return e;
        }
        match unsupported.len() {
            0 => Self::no_provider(cap),
            1 => unsupported.remove(0),
            _ => {
                let operation = match &unsupported[0] {
                    FinanceError::NotSupported { operation, .. } => *operation,
                    _ => return Self::no_provider(cap),
                };
                let tried = unsupported
                    .iter()
                    .filter_map(|e| match e {
                        FinanceError::NotSupported { provider, .. } => Some(*provider),
                        _ => None,
                    })
                    .collect();
                FinanceError::no_provider_supports(operation, tried)
            }
        }
    }

    /// Call `f(p)`, retrying in place on `FinanceError::RateLimited` per
    /// `self.retry_policy`. A `retry_after` hint beyond the policy's
    /// `max_retry_after` is returned at once instead of waited on. With no
    /// policy configured this is exactly `f(p).await`.
    async fn call_with_retry<T, F, Fut>(&self, p: &Arc<dyn ProviderAdapter>, f: &F) -> Result<T>
    where
        F: Fn(&Arc<dyn ProviderAdapter>) -> Fut,
        Fut: std::future::Future<Output = Result<T>>,
    {
        let id = p.id();
        let Some(policy) = self.retry_policy.as_ref() else {
            return f(p).await.map_err(|e| e.with_provider(id));
        };
        let mut seed = crate::backoff::seed_from_time();
        let mut attempt: u32 = 0;
        loop {
            match f(p).await.map_err(|e| e.with_provider(id)) {
                Ok(v) => return Ok(v),
                Err(FinanceError::RateLimited { retry_after, .. })
                    if attempt + 1 < policy.max_attempts
                        && retry_after.is_none_or(|hint| hint <= policy.max_retry_after) =>
                {
                    let delay = policy.delay_for(attempt, retry_after, &mut seed);
                    tokio::time::sleep(delay).await;
                    attempt += 1;
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// Record a candidate's outcome in the health tracker. Some errors aren't
    /// provider failures and are excluded from health accounting:
    /// `NotSupported` (try the next candidate), `SymbolNotFound` and
    /// `InvalidParameter` (the caller asked for something invalid), and
    /// `ProviderNotConfigured` (the caller supplied no credentials).
    fn record_health<T>(&self, provider: Provider, result: &Result<T>) {
        match result {
            Ok(_) => self.health.record(provider, true, None),
            Err(
                FinanceError::NotSupported { .. }
                | FinanceError::SymbolNotFound { .. }
                | FinanceError::InvalidParameter { .. }
                | FinanceError::ProviderNotConfigured { .. },
            ) => {}
            Err(e) => self.health.record(provider, false, Some(e.to_string())),
        }
    }

    #[doc(hidden)]
    pub async fn scope<F: std::future::Future>(&self, f: F) -> F::Output {
        crate::kit::keys::scope(Arc::clone(&self.api_keys), f).await
    }

    #[doc(hidden)]
    pub async fn fetch<T, F, Fut>(&self, cap: Capability, f: F) -> Result<T>
    where
        F: Fn(&Arc<dyn ProviderAdapter>) -> Fut,
        Fut: std::future::Future<Output = Result<T>>,
    {
        if self.api_keys.is_empty() {
            return self.dispatch(cap, f).await;
        }
        // Boxed so the scoped variant does not enlarge the future every
        // dispatch builds; only callers that configure a key pay for it.
        Box::pin(crate::kit::keys::scope(
            Arc::clone(&self.api_keys),
            self.dispatch(cap, f),
        ))
        .await
    }

    async fn dispatch<T, F, Fut>(&self, cap: Capability, f: F) -> Result<T>
    where
        F: Fn(&Arc<dyn ProviderAdapter>) -> Fut,
        Fut: std::future::Future<Output = Result<T>>,
    {
        let candidates = self.candidates_for(cap);
        if candidates.is_empty() {
            return Err(Self::no_provider(cap));
        }
        match self.routes.fetch_mode_for(cap) {
            Fetch::Sequential => {
                let mut last = None;
                let mut unsupported = Vec::new();
                for p in &candidates {
                    let result = self.call_with_retry(p, &f).await;
                    self.record_health(p.id(), &result);
                    match result {
                        Ok(v) => return Ok(v),
                        Err(e @ FinanceError::NotSupported { .. }) => unsupported.push(e),
                        Err(e) => last = Some(Self::stronger(last, e)),
                    }
                }
                Err(Self::finish_err(cap, last, unsupported))
            }
            Fetch::Parallel => {
                let mut futs = futures::stream::FuturesUnordered::new();
                for p in &candidates {
                    let id = p.id();
                    // Capture `&f` (Copy) rather than `f` itself: `f: F` isn't
                    // necessarily `Copy`, and `async move` would otherwise try
                    // (and fail) to move it out on every loop iteration.
                    let f_ref = &f;
                    futs.push(async move {
                        let result = self.call_with_retry(p, f_ref).await;
                        self.record_health(id, &result);
                        result
                    });
                }
                let mut last = None;
                let mut unsupported = Vec::new();
                while let Some(r) = futs.next().await {
                    match r {
                        Ok(v) => return Ok(v),
                        Err(e @ FinanceError::NotSupported { .. }) => unsupported.push(e),
                        Err(e) => last = Some(Self::stronger(last, e)),
                    }
                }
                Err(Self::finish_err(cap, last, unsupported))
            }
        }
    }

    /// Fetch one page. A continuation stays on the provider that issued it and must
    /// match `operation` and `identity`; the returned continuation is bound to both.
    pub(crate) async fn fetch_paged<T, F, Fut>(
        &self,
        cap: Capability,
        operation: super::Operation,
        identity: &str,
        cursor: Option<&crate::PageCursor>,
        f: F,
    ) -> Result<crate::ProviderPage<T>>
    where
        F: Fn(&Arc<dyn ProviderAdapter>) -> Fut,
        Fut: std::future::Future<Output = Result<crate::ProviderPage<T>>>,
    {
        // A custom adapter builds its own `ProviderPage`, so its `provider_id` can't be
        // trusted to name the adapter that answered.
        let answered_by = |p: &Arc<dyn ProviderAdapter>| {
            let id = p.id();
            let page = f(p);
            async move {
                let mut page = page.await.map_err(|e| e.with_provider(id))?;
                page.provider_id = id;
                Ok(page)
            }
        };
        let mut page = match cursor {
            Some(cursor) => {
                cursor.validate(operation, identity)?;
                self.fetch_from(cursor.provider(), cap, answered_by).await?
            }
            None => self.fetch(cap, answered_by).await?,
        };
        if let Some(next) = &mut page.next {
            if next.provider() != page.provider_id {
                return Err(FinanceError::response_structure(
                    "next",
                    "continuation belongs to another provider",
                ));
            }
            next.bind(operation, identity);
        }
        Ok(page)
    }

    async fn fetch_from<T, F, Fut>(
        &self,
        provider: super::Provider,
        cap: Capability,
        f: F,
    ) -> Result<T>
    where
        F: Fn(&Arc<dyn ProviderAdapter>) -> Fut,
        Fut: std::future::Future<Output = Result<T>>,
    {
        let p = self
            .candidates_for(cap)
            .into_iter()
            .find(|p| p.id() == provider)
            .ok_or_else(|| {
                FinanceError::invalid_parameter(
                    "cursor",
                    "cursor provider is not configured on this route",
                )
            })?;
        self.call_one(p, &f).await
    }

    async fn call_one<T, F, Fut>(&self, p: &Arc<dyn ProviderAdapter>, f: &F) -> Result<T>
    where
        F: Fn(&Arc<dyn ProviderAdapter>) -> Fut,
        Fut: std::future::Future<Output = Result<T>>,
    {
        self.scope(async {
            let result = self.call_with_retry(p, f).await;
            self.record_health(p.id(), &result);
            result
        })
        .await
    }

    #[doc(hidden)]
    pub async fn economic_release_dates(
        &self,
    ) -> Result<Vec<crate::models::economic::ReleaseDate>> {
        let call = |p: &Arc<dyn ProviderAdapter>| {
            let p = p.clone();
            async move {
                p.as_economic()
                    .ok_or_else(|| p.not_supported(super::Operation::EconomicReleaseDates))?
                    .fetch_economic_release_dates()
                    .await
            }
        };
        if self.routes.map.contains_key(&Capability::ECONOMIC) {
            match self.fetch(Capability::ECONOMIC, &call).await {
                Err(
                    FinanceError::NotSupported { .. }
                    | FinanceError::NoProviderSupports { .. }
                    | FinanceError::NoProviderAvailable { .. },
                ) => {}
                routed => return routed,
            }
        }
        self.release_dates_fallback(call).await
    }

    #[cfg(feature = "fred")]
    async fn release_dates_fallback<F, Fut>(
        &self,
        call: F,
    ) -> Result<Vec<crate::models::economic::ReleaseDate>>
    where
        F: Fn(&Arc<dyn ProviderAdapter>) -> Fut,
        Fut: std::future::Future<Output = Result<Vec<crate::models::economic::ReleaseDate>>>,
    {
        match self.adapter(Provider::Fred) {
            Some(fred) => self.call_one(fred, &call).await,
            None => self.fetch(Capability::ECONOMIC, &call).await,
        }
    }

    #[cfg(not(feature = "fred"))]
    async fn release_dates_fallback<F, Fut>(
        &self,
        call: F,
    ) -> Result<Vec<crate::models::economic::ReleaseDate>>
    where
        F: Fn(&Arc<dyn ProviderAdapter>) -> Fut,
        Fut: std::future::Future<Output = Result<Vec<crate::models::economic::ReleaseDate>>>,
    {
        self.fetch(Capability::ECONOMIC, &call).await
    }

    #[doc(hidden)]
    pub fn adapter(&self, id: super::Provider) -> Option<&Arc<dyn ProviderAdapter>> {
        self.providers.iter().find(|p| p.id() == id)
    }
}

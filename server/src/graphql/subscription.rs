//! GraphQL `SubscriptionRoot`: real-time price and feed streams.

use std::collections::HashSet;
use std::pin::Pin;
use std::task;

use async_graphql::{Context, Error, Result, Subscription};
use finance_query::feeds::FeedSource;
use finance_query::{FinanceError, StreamErrorKind};
use futures_util::{Stream, StreamExt};

use finance_query::streaming::{AlertEvaluator, AlertRule};

use super::error::{bad_request, finance_error_to_gql};
use super::types::feeds::GqlFeedEntry;
use super::types::streaming::{GqlAlertEvent, GqlAlertRuleInput, GqlPriceUpdate};
use crate::limits::{MaxBatch, NO_SYMBOLS};
use crate::{AppState, FeedHub, SentLinks, StreamHub, stream_symbol};

pub struct SubscriptionRoot;

#[Subscription]
impl SubscriptionRoot {
    /// Subscribe to real-time price updates for the given ticker symbols.
    ///
    /// The stream yields a `GqlPriceUpdate` whenever the upstream Yahoo Finance
    /// WebSocket delivers a matching price tick. Symbols are ref-counted across
    /// all active subscriptions, so upstream subscribes only once per symbol.
    async fn price_stream(
        &self,
        ctx: &Context<'_>,
        #[graphql(validator(custom = "MaxBatch"))] symbols: Vec<String>,
    ) -> Result<impl Stream<Item = Result<GqlPriceUpdate>>> {
        let subscribed: HashSet<String> = symbols.iter().filter_map(|s| stream_symbol(s)).collect();
        if subscribed.is_empty() {
            return Err(bad_request(NO_SYMBOLS));
        }
        let state = ctx.data::<AppState>()?;
        let hub = state.stream_hub.clone();

        hub.subscribe_symbols(&symbols)
            .await
            .map_err(|e| finance_error_to_gql(&e))?;

        let guard = SubscriptionGuard {
            hub: hub.clone(),
            symbols,
        };

        let hub_stream = hub
            .resubscribe()
            .await
            .ok_or_else(|| stream_closed("price stream unavailable"))?;

        let filtered = hub_stream
            .filter(move |t| {
                std::future::ready(
                    t.as_ref()
                        .map_or(true, |t| subscribed.contains(&t.update().symbol)),
                )
            })
            .map(|t| {
                t.map(|t| GqlPriceUpdate::from(t.update().clone()))
                    .map_err(|e| finance_error_to_gql(&e))
            });

        Ok(Guarded {
            _guard: guard,
            inner: Box::pin(filtered),
        })
    }

    /// Subscribe to threshold-triggered price alerts.
    ///
    /// Same upstream as `priceStream`, but only ticks that satisfy one of the
    /// supplied rules are sent. The predicate is evaluated here rather than
    /// pushing every tick to the client. Symbols are derived from the rules
    /// and ref-counted through the same hub.
    async fn price_alerts(
        &self,
        ctx: &Context<'_>,
        #[graphql(validator(custom = "MaxBatch"))] rules: Vec<GqlAlertRuleInput>,
    ) -> Result<impl Stream<Item = Result<GqlAlertEvent>>> {
        if rules.is_empty() {
            return Err(bad_request("at least one alert rule is required"));
        }

        let state = ctx.data::<AppState>()?;
        let hub = state.stream_hub.clone();

        let rules: Vec<AlertRule> = rules.into_iter().map(AlertRule::from).collect();
        let mut evaluator = AlertEvaluator::new(rules);
        let symbols = evaluator.symbols();
        if symbols.iter().all(|s| stream_symbol(s).is_none()) {
            return Err(bad_request(NO_SYMBOLS));
        }

        hub.subscribe_symbols(&symbols)
            .await
            .map_err(|e| finance_error_to_gql(&e))?;

        // Pre-filter on the rules' symbols: the hub carries every symbol any
        // client anywhere subscribed to.
        let watched: HashSet<String> = symbols.iter().cloned().collect();
        let guard = SubscriptionGuard {
            hub: hub.clone(),
            symbols,
        };

        let hub_stream = hub
            .resubscribe()
            .await
            .ok_or_else(|| stream_closed("price stream unavailable"))?;

        let alerts = hub_stream
            .filter(move |t| {
                std::future::ready(
                    t.as_ref()
                        .map_or(true, |t| watched.contains(&t.update().symbol)),
                )
            })
            .flat_map(move |tick| {
                let events = match tick {
                    Ok(tick) => evaluator
                        .evaluate(tick.update())
                        .into_iter()
                        .map(|event| Ok(GqlAlertEvent::from(event)))
                        .collect(),
                    Err(e) => vec![Err(finance_error_to_gql(&e))],
                };
                futures_util::stream::iter(events)
            })
            .boxed();

        Ok(Guarded {
            _guard: guard,
            inner: alerts,
        })
    }

    /// Subscribe to a continuous stream of new RSS/Atom feed entries from the
    /// given sources.
    ///
    /// RSS/Atom has no push transport of its own, so the stream is backed by
    /// a shared poll loop (`finance_query::streaming::NewsStream`). This
    /// field yields entries as they're first seen, each URL once, same
    /// contract as `GET /v2/feeds/stream`. Sources are ref-counted across all
    /// active subscriptions, so upstream polls each source only once.
    async fn feed_stream(
        &self,
        ctx: &Context<'_>,
        #[graphql(validator(custom = "MaxBatch"))] sources: Option<Vec<String>>,
        form_type: Option<String>,
    ) -> Result<impl Stream<Item = Result<GqlFeedEntry>>> {
        let state = ctx.data::<AppState>()?;
        let hub = state.feed_hub.clone();

        let parsed =
            crate::services::feeds::parse_sources(sources.as_deref(), form_type.as_deref())
                .map_err(bad_request)?;

        hub.subscribe_sources(&parsed)
            .await
            .map_err(|e| finance_error_to_gql(&e))?;
        let subscribed: HashSet<String> = parsed.iter().map(FeedSource::name).collect();
        let guard = FeedSubscriptionGuard {
            hub: hub.clone(),
            sources: parsed,
        };

        let hub_stream = hub
            .resubscribe()
            .await
            .ok_or_else(|| stream_closed("feed stream unavailable"))?;

        let mut sent = SentLinks::default();
        let filtered = hub_stream
            .filter(move |entry| {
                std::future::ready(
                    entry
                        .as_ref()
                        .map_or(true, |entry| sent.admits(&subscribed, entry)),
                )
            })
            .map(|entry| {
                entry
                    .map(GqlFeedEntry::from)
                    .map_err(|e| finance_error_to_gql(&e))
            });

        Ok(Guarded {
            _guard: guard,
            inner: Box::pin(filtered),
        })
    }
}

fn stream_closed(context: &str) -> Error {
    finance_error_to_gql(&FinanceError::stream(StreamErrorKind::Closed, context))
}

/// RAII guard that unsubscribes symbols when the GraphQL subscription is dropped.
struct SubscriptionGuard {
    hub: StreamHub,
    symbols: Vec<String>,
}

impl Drop for SubscriptionGuard {
    fn drop(&mut self) {
        let hub = self.hub.clone();
        let symbols = std::mem::take(&mut self.symbols);
        tokio::spawn(async move {
            hub.unsubscribe_symbols(&symbols).await;
        });
    }
}

/// A stream that keeps an RAII guard alive for as long as it is polled, so
/// dropping the subscription releases whatever the guard holds.
struct Guarded<T, G> {
    _guard: G,
    inner: Pin<Box<dyn Stream<Item = T> + Send>>,
}

// SAFETY: `Pin<Box<T>>` is always `Unpin` (the box pointer can be moved), and
// the guards stored here contain no pinned fields.
impl<T, G> Unpin for Guarded<T, G> {}

impl<T, G> Stream for Guarded<T, G> {
    type Item = T;

    fn poll_next(
        mut self: Pin<&mut Self>,
        cx: &mut task::Context<'_>,
    ) -> task::Poll<Option<Self::Item>> {
        self.inner.as_mut().poll_next(cx)
    }
}

/// RAII guard that unsubscribes sources when the GraphQL subscription is dropped.
struct FeedSubscriptionGuard {
    hub: FeedHub,
    sources: Vec<FeedSource>,
}

impl Drop for FeedSubscriptionGuard {
    fn drop(&mut self) {
        let hub = self.hub.clone();
        let sources = std::mem::take(&mut self.sources);
        tokio::spawn(async move {
            hub.unsubscribe_sources(&sources).await;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_symbol_list_with_nothing_but_blanks_is_refused() {
        let schema = crate::graphql::build_schema(AppState {
            cache: crate::cache::Cache::new(None).await,
            stream_hub: StreamHub::new(),
            feed_hub: FeedHub::new(),
            providers: std::sync::Arc::new(
                finance_query::Providers::builder()
                    .providers([])
                    .build()
                    .await
                    .unwrap(),
            ),
        });

        for subscription in [
            "subscription { priceStream(symbols: []) { symbol } }",
            r#"subscription { priceStream(symbols: [" "]) { symbol } }"#,
            r#"subscription { priceAlerts(rules: [{symbol: " ", condition: PRICE_ABOVE, value: 1.0}]) { threshold } }"#,
        ] {
            let response = schema.execute_stream(subscription).next().await.unwrap();
            let error = &response.errors[0];
            assert_eq!(
                error.message, "at least one symbol is required",
                "{subscription}"
            );
            let status = error.extensions.as_ref().and_then(|ext| ext.get("status"));
            assert_eq!(
                status.and_then(|v| serde_json::to_value(v).ok()),
                Some(serde_json::json!(400)),
                "{subscription}"
            );
        }
    }
}

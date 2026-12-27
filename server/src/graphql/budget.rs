//! Per-request budget of coin TVL history fetches.

use std::sync::atomic::{AtomicUsize, Ordering};

use async_graphql::{Context, Request, Result};

use super::error::{bad_request, internal_error};
use crate::limits::COIN_HISTORY_BUDGET;

/// How many `cryptoCoins { tvlHistory }` fetches this request may make.
/// Each coin's history is its own upstream request, and complexity counts a
/// list item's fields once however long the list is.
pub(crate) struct CoinHistoryBudget {
    limit: usize,
    spent: AtomicUsize,
}

impl CoinHistoryBudget {
    pub(crate) fn new(limit: usize) -> Self {
        Self {
            limit,
            spent: AtomicUsize::new(0),
        }
    }
}

/// Give `request` a fresh coin history budget.
pub(crate) fn with_budget(request: Request) -> Request {
    request.data(CoinHistoryBudget::new(COIN_HISTORY_BUDGET))
}

/// Spend one coin history fetch, or refuse once the request has used them all.
pub(crate) fn spend_coin_history(ctx: &Context<'_>) -> Result<()> {
    let budget = ctx
        .data_opt::<CoinHistoryBudget>()
        .ok_or_else(|| internal_error("request has no coin history budget"))?;
    match budget.spent.fetch_add(1, Ordering::Relaxed) < budget.limit {
        true => Ok(()),
        false => Err(bad_request(format!(
            "one request may ask TVL history for at most {COIN_HISTORY_BUDGET} coins"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_graphql::{EmptyMutation, EmptySubscription, Object, Schema};

    struct Query;

    #[Object]
    impl Query {
        async fn spend(&self, ctx: &Context<'_>) -> Result<bool> {
            spend_coin_history(ctx).map(|()| true)
        }
    }

    fn spends(n: usize) -> String {
        let fields: Vec<String> = (0..n).map(|i| format!("s{i}: spend")).collect();
        format!("{{ {} }}", fields.join(" "))
    }

    #[tokio::test]
    async fn the_budget_refuses_the_fetch_past_it() {
        let schema = Schema::new(Query, EmptyMutation, EmptySubscription);
        let response = schema
            .execute(with_budget(Request::new(spends(COIN_HISTORY_BUDGET + 1))))
            .await;

        assert_eq!(response.errors.len(), 1, "{:?}", response.errors);
        assert_eq!(
            response.errors[0].message,
            format!("one request may ask TVL history for at most {COIN_HISTORY_BUDGET} coins")
        );
    }

    #[tokio::test]
    async fn each_request_gets_its_own_budget() {
        let schema = Schema::new(Query, EmptyMutation, EmptySubscription);
        for _ in 0..2 {
            let response = schema
                .execute(with_budget(Request::new(spends(COIN_HISTORY_BUDGET))))
                .await;
            assert!(response.errors.is_empty(), "{:?}", response.errors);
        }
    }

    async fn coin_history_schema() -> (
        crate::graphql::FinanceSchema,
        std::sync::Arc<finance_query::Providers>,
        mockito::Server,
    ) {
        use finance_query::{Capability, Provider, Providers};
        let mut upstream = mockito::Server::new_with_opts_async(Default::default()).await;
        upstream
            .mock("GET", "/api/v3/coins/markets")
            .match_query(mockito::Matcher::Any)
            .with_body(r#"[{"id": "a", "symbol": "a", "name": "a"}, {"id": "b", "symbol": "b", "name": "b"}]"#)
            .create_async()
            .await;
        upstream
            .mock("GET", mockito::Matcher::Regex("^/protocol/".into()))
            .with_body(r#"{"tvl": [{"date": 1705276800, "totalLiquidityUSD": 4.0}]}"#)
            .create_async()
            .await;
        let providers = std::sync::Arc::new(
            Providers::builder()
                .providers([Provider::CoinGecko, Provider::DefiLlama])
                .endpoint(Provider::CoinGecko, upstream.url())
                .endpoint(Provider::DefiLlama, upstream.url())
                .route(
                    Capability::CRYPTO,
                    [Provider::CoinGecko, Provider::DefiLlama],
                )
                .build()
                .await
                .unwrap(),
        );
        let schema = crate::graphql::build_schema(crate::AppState {
            cache: crate::cache::Cache::new(None).await,
            stream_hub: crate::StreamHub::new(),
            feed_hub: crate::FeedHub::new(),
            providers: std::sync::Arc::clone(&providers),
        });
        (schema, providers, upstream)
    }

    #[tokio::test]
    async fn aliased_coin_lists_share_one_history_budget() {
        let (schema, providers, _upstream) = coin_history_schema().await;
        let query = "{ a: cryptoCoins(count: 2) { nodes { tvlHistory { nodes { tvl } } } } \
                     b: cryptoCoins(count: 2) { nodes { ...History } } } \
                     fragment History on GqlCoinQuote { tvlHistory { nodes { tvl } } }";
        let request = Request::new(query).data(CoinHistoryBudget::new(3));

        let response = providers.scope(schema.execute(request)).await;

        let data = response.data.into_json().unwrap();
        assert!(!data.is_null(), "{:?}", response.errors);
        let fetched = ["a", "b"]
            .iter()
            .flat_map(|alias| data[alias]["nodes"].as_array().unwrap().clone())
            .filter(|node| !node["tvlHistory"].is_null())
            .count();
        assert_eq!(fetched, 3, "{data}");
        assert_eq!(response.errors.len(), 1, "{:?}", response.errors);
    }

    #[tokio::test]
    async fn a_request_without_a_budget_is_refused() {
        let schema = Schema::new(Query, EmptyMutation, EmptySubscription);
        let response = schema.execute(spends(1)).await;

        assert_eq!(
            response.errors[0].message,
            "request has no coin history budget"
        );
    }
}

//! Per-request budget of coin TVL history fetches.

use std::sync::atomic::{AtomicUsize, Ordering};

use async_graphql::{Context, Request, Result};

use super::error::{bad_request, internal_error};
use crate::limits::COIN_HISTORY_BUDGET;

/// How many `cryptoCoins { tvlHistory }` fetches this request has made.
/// Each coin's history is its own upstream request, and complexity counts a
/// list item's fields once however long the list is.
pub(crate) struct CoinHistoryBudget(AtomicUsize);

/// Give `request` a fresh coin history budget.
pub(crate) fn with_budget(request: Request) -> Request {
    request.data(CoinHistoryBudget(AtomicUsize::new(0)))
}

/// Spend one coin history fetch, or refuse once the request has used them all.
pub(crate) fn spend_coin_history(ctx: &Context<'_>) -> Result<()> {
    let budget = ctx
        .data_opt::<CoinHistoryBudget>()
        .ok_or_else(|| internal_error("request has no coin history budget"))?;
    match budget.0.fetch_add(1, Ordering::Relaxed) < COIN_HISTORY_BUDGET {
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
    async fn a_request_without_a_budget_is_refused() {
        let schema = Schema::new(Query, EmptyMutation, EmptySubscription);
        let response = schema.execute(spends(1)).await;

        assert_eq!(
            response.errors[0].message,
            "request has no coin history budget"
        );
    }
}

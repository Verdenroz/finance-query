use std::sync::Arc;

use finance_query::{Capability, Provider, Providers};
use finance_query_server::{AppState, FeedHub, StreamHub, cache::Cache, graphql};
use mockito::{Matcher, Server, ServerOpts};
use serde_json::{Value, json};

async fn coin_server(ids: &[&str]) -> Server {
    let mut server = Server::new_with_opts_async(ServerOpts::default()).await;
    let coins: Vec<Value> = ids
        .iter()
        .map(|id| json!({"id": id, "symbol": id, "name": id}))
        .collect();
    server
        .mock("GET", "/api/v3/coins/markets")
        .match_query(Matcher::Any)
        .with_body(Value::from(coins).to_string())
        .create_async()
        .await;
    server
}

async fn execute(server: &Server, query: &str) -> Value {
    execute_each(server, &[query]).await.remove(0)
}

/// Run each query as its own request against one schema.
async fn execute_each(server: &Server, queries: &[&str]) -> Vec<Value> {
    let providers = Arc::new(
        Providers::builder()
            .providers([Provider::CoinGecko, Provider::DefiLlama])
            .endpoint(Provider::CoinGecko, server.url())
            .endpoint(Provider::DefiLlama, server.url())
            .route(
                Capability::CRYPTO,
                [Provider::CoinGecko, Provider::DefiLlama],
            )
            .build()
            .await
            .unwrap(),
    );
    let schema = graphql::build_schema(AppState {
        cache: Cache::new(None).await,
        stream_hub: StreamHub::new(),
        feed_hub: FeedHub::new(),
        providers: Arc::clone(&providers),
    });
    let mut responses = Vec::new();
    for query in queries {
        let response = providers
            .scope(graphql::execute(&schema, (*query).into()))
            .await;
        responses.push(serde_json::to_value(response).unwrap());
    }
    responses
}

fn coin_ids(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("coin-{i}")).collect()
}

async fn history_server(coins: usize) -> Server {
    let ids = coin_ids(coins);
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    let mut server = coin_server(&ids).await;
    server
        .mock("GET", Matcher::Regex("^/protocol/".into()))
        .with_body(json!({"tvl": [{"date": 1705276800, "totalLiquidityUSD": 4.0}]}).to_string())
        .create_async()
        .await;
    server
}

fn history_count(nodes: &Value) -> usize {
    nodes
        .as_array()
        .unwrap()
        .iter()
        .filter(|node| !node["tvlHistory"].is_null())
        .count()
}

fn budget_errors(response: &Value) -> usize {
    response["errors"].as_array().map_or(0, |errors| {
        errors
            .iter()
            .filter(|e| {
                e["message"]
                    .as_str()
                    .is_some_and(|m| m.contains("TVL history for at most 200 coins"))
            })
            .count()
    })
}

#[tokio::test]
async fn one_coins_defillama_outcome_does_not_fail_the_others() {
    let mut server = coin_server(&["aave-v3", "bitcoin", "broken"]).await;
    server
        .mock("GET", "/lite/protocols2")
        .match_query(Matcher::Any)
        .with_body(
            json!({
                "protocols": [{"name": "Aave V3", "chains": [], "chainTvls": {}, "tvl": 10000.0}],
                "parentProtocols": []
            })
            .to_string(),
        )
        .create_async()
        .await;
    server
        .mock("GET", "/protocol/aave-v3")
        .with_body(json!({"tvl": [{"date": 1705276800, "totalLiquidityUSD": 4.0}]}).to_string())
        .create_async()
        .await;
    server
        .mock("GET", "/protocol/bitcoin")
        .with_status(400)
        .with_body("Protocol not found")
        .create_async()
        .await;
    server
        .mock("GET", "/protocol/broken")
        .with_status(500)
        .create_async()
        .await;

    let response = execute(
        &server,
        "{ cryptoCoins(count: 3) { nodes { id tvl { tvl } tvlHistory { nodes { tvl } } } } }",
    )
    .await;

    assert_eq!(
        response["data"]["cryptoCoins"]["nodes"],
        json!([
            {"id": "aave-v3", "tvl": {"tvl": 10000.0}, "tvlHistory": {"nodes": [{"tvl": 4.0}]}},
            {"id": "bitcoin", "tvl": null, "tvlHistory": null},
            {"id": "broken", "tvl": null, "tvlHistory": null}
        ]),
        "{response}"
    );
    let errors = response["errors"].as_array().unwrap();
    assert_eq!(errors.len(), 1, "{response}");
    assert_eq!(
        errors[0]["path"],
        json!(["cryptoCoins", "nodes", 2, "tvlHistory"])
    );
    assert_eq!(errors[0]["extensions"]["status"], 502);
}

#[tokio::test]
async fn a_defillama_outage_leaves_the_coins_and_reports_each_tvl() {
    let mut server = coin_server(&["aave-v3"]).await;
    server
        .mock("GET", "/lite/protocols2")
        .match_query(Matcher::Any)
        .with_status(500)
        .create_async()
        .await;

    let response = execute(
        &server,
        "{ cryptoCoins(count: 1) { nodes { id tvl { tvl } } } }",
    )
    .await;

    assert_eq!(
        response["data"]["cryptoCoins"]["nodes"],
        json!([{"id": "aave-v3", "tvl": null}]),
        "{response}"
    );
    assert_eq!(
        response["errors"][0]["path"],
        json!(["cryptoCoins", "nodes", 0, "tvl"])
    );
}

#[tokio::test]
async fn each_request_fetches_tvl_history_for_at_most_200_coins() {
    let server = history_server(150).await;
    let over_budget = "query { a: cryptoCoins(count: 150) { nodes { tvlHistory { nodes { tvl } } } } \
                       b: cryptoCoins(count: 150) { nodes { ...History } } } \
                       fragment History on GqlCoinQuote { tvlHistory { nodes { tvl } } }";
    let next = "{ cryptoCoins(count: 150) { nodes { tvlHistory { nodes { tvl } } } } }";

    let responses = execute_each(&server, &[over_budget, next]).await;

    let data = &responses[0]["data"];
    let fetched = history_count(&data["a"]["nodes"]) + history_count(&data["b"]["nodes"]);
    assert_eq!(fetched, 200, "{}", responses[0]);
    assert_eq!(budget_errors(&responses[0]), 100);
    let next = &responses[1];
    assert_eq!(
        history_count(&next["data"]["cryptoCoins"]["nodes"]),
        150,
        "{next}"
    );
    assert_eq!(budget_errors(next), 0);
}

#[tokio::test]
async fn current_tvl_is_not_charged_to_the_history_budget() {
    let ids = coin_ids(250);
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    let mut server = coin_server(&ids).await;
    server
        .mock("GET", "/lite/protocols2")
        .match_query(Matcher::Any)
        .with_body(json!({"protocols": [], "parentProtocols": []}).to_string())
        .create_async()
        .await;

    let response = execute(
        &server,
        "{ cryptoCoins(count: 250) { nodes { id tvl { tvl } } } }",
    )
    .await;

    assert_eq!(
        response["data"]["cryptoCoins"]["nodes"]
            .as_array()
            .unwrap()
            .len(),
        250
    );
    assert!(response.get("errors").is_none(), "{response}");
}

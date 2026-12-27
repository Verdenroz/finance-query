use async_graphql::{Name, Variables};
use axum::{
    extract::{Extension, Path, Query},
    http::StatusCode,
    response::{IntoResponse, Json},
};
use finance_query_server::graphql::{
    self,
    fields::{
        GQL_COIN_VALID_FIELDS, GQL_CRYPTO_SYMBOL_MATCH_VALID_FIELDS,
        GQL_GLOBAL_CRYPTO_STATS_VALID_FIELDS, GQL_NEWS_VALID_FIELDS,
        GQL_TRENDING_COIN_VALID_FIELDS, NEWS_COMPOSITE_FIELDS, escape_gql_string, unwrap_field,
    },
    pagination::build_connection_selection,
};
use finance_query_server::params::{
    CryptoCoinQuery, CryptoCoinsQuery, CryptoGlobalQuery, CryptoSearchQuery, CryptoTrendingQuery,
    MarketNewsQuery,
};
use tracing::info;

use super::gql_bridge::{
    build_rest_composite_selection, build_rest_selection, connection_args, execute_gql_rest,
    unwrap_connection,
};

/// Query: `vsCurrency` (alias `vs_currency`) (str, default "usd"), `count` (u32, 1 to 250, default 50)
pub(crate) async fn get_crypto_coins(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Query(params): Query<CryptoCoinsQuery>,
) -> impl IntoResponse {
    let inner_selection = build_rest_selection(params.fields.as_deref(), GQL_COIN_VALID_FIELDS);
    let selection = build_connection_selection(&inner_selection);
    let conn_args = connection_args(params.limit, params.cursor.as_deref());
    let conn_args_str = if conn_args.is_empty() {
        String::new()
    } else {
        format!(", {}", conn_args.join(", "))
    };
    let query = format!(
        "query {{ cryptoCoins(vsCurrency: \"{}\", count: {}{}) {} }}",
        escape_gql_string(&params.vs_currency),
        params.count,
        conn_args_str,
        selection
    );

    info!(
        "Fetching top {} crypto coins (vs {})",
        params.count, params.vs_currency
    );

    let data = match execute_gql_rest(&schema, &query, Variables::default()).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };
    let paginated = params.limit.is_some() || params.cursor.is_some();
    let result = unwrap_connection(unwrap_field(data, "cryptoCoins"), paginated);
    (StatusCode::OK, Json(result)).into_response()
}

/// GET /v2/crypto/coins/{id}
///
/// Query: `vsCurrency` (alias `vs_currency`) (str, default "usd")
pub(crate) async fn get_crypto_coin(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Path(coin_id): Path<String>,
    Query(params): Query<CryptoCoinQuery>,
) -> impl IntoResponse {
    let selection = build_rest_selection(params.fields.as_deref(), GQL_COIN_VALID_FIELDS);
    let query = format!(
        "query GetCoin($id: String!) {{ cryptoCoin(id: $id, vsCurrency: \"{}\") {} }}",
        escape_gql_string(&params.vs_currency),
        selection
    );
    let mut vars = Variables::default();
    vars.insert(Name::new("id"), coin_id.clone().into());

    info!(
        "Fetching crypto coin: {} (vs {})",
        coin_id, params.vs_currency
    );

    let data = match execute_gql_rest(&schema, &query, vars).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };
    (StatusCode::OK, Json(unwrap_field(data, "cryptoCoin"))).into_response()
}

/// GET /v2/crypto/trending
pub(crate) async fn get_crypto_trending(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Query(params): Query<CryptoTrendingQuery>,
) -> impl IntoResponse {
    let inner_selection =
        build_rest_selection(params.fields.as_deref(), GQL_TRENDING_COIN_VALID_FIELDS);
    let selection = build_connection_selection(&inner_selection);
    let conn_args = connection_args(params.limit, params.cursor.as_deref());
    let conn_args_str = if conn_args.is_empty() {
        String::new()
    } else {
        format!("({})", conn_args.join(", "))
    };
    let query = format!("query {{ cryptoTrending{conn_args_str} {selection} }}");

    info!("Fetching trending crypto coins");

    let data = match execute_gql_rest(&schema, &query, Variables::default()).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };
    let paginated = params.limit.is_some() || params.cursor.is_some();
    let result = unwrap_connection(unwrap_field(data, "cryptoTrending"), paginated);
    (StatusCode::OK, Json(result)).into_response()
}

/// GET /v2/crypto/search
pub(crate) async fn get_crypto_search(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Query(params): Query<CryptoSearchQuery>,
) -> impl IntoResponse {
    let inner_selection = build_rest_selection(
        params.fields.as_deref(),
        GQL_CRYPTO_SYMBOL_MATCH_VALID_FIELDS,
    );
    let selection = build_connection_selection(&inner_selection);
    let conn_args = connection_args(params.limit, params.cursor.as_deref());
    let conn_args_str = if conn_args.is_empty() {
        String::new()
    } else {
        format!(", {}", conn_args.join(", "))
    };
    let query = format!(
        "query Search($q: String!) {{ cryptoSearch(query: $q, limit: {}{}) {} }}",
        params.limit_results, conn_args_str, selection
    );
    let mut vars = Variables::default();
    vars.insert(Name::new("q"), params.query.clone().into());

    info!("Searching CoinGecko for: {}", params.query);

    let data = match execute_gql_rest(&schema, &query, vars).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };
    let paginated = params.limit.is_some() || params.cursor.is_some();
    let result = unwrap_connection(unwrap_field(data, "cryptoSearch"), paginated);
    (StatusCode::OK, Json(result)).into_response()
}

/// GET /v2/crypto/global
pub(crate) async fn get_crypto_global(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Query(params): Query<CryptoGlobalQuery>,
) -> impl IntoResponse {
    let selection = build_rest_selection(
        params.fields.as_deref(),
        GQL_GLOBAL_CRYPTO_STATS_VALID_FIELDS,
    );
    let query = format!("query {{ cryptoGlobal {selection} }}");

    info!("Fetching global crypto market stats");

    let data = match execute_gql_rest(&schema, &query, Variables::default()).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };
    (StatusCode::OK, Json(unwrap_field(data, "cryptoGlobal"))).into_response()
}

/// GET /v2/crypto/news
///
/// Market-wide crypto news from FMP when `FMP_API_KEY` is set, otherwise GDELT.
pub(crate) async fn get_crypto_news(
    Extension(schema): Extension<graphql::FinanceSchema>,
    Query(params): Query<MarketNewsQuery>,
) -> impl IntoResponse {
    let inner_selection = build_rest_composite_selection(
        params.fields.as_deref(),
        GQL_NEWS_VALID_FIELDS,
        NEWS_COMPOSITE_FIELDS,
    );
    let selection = build_connection_selection(&inner_selection);
    let conn_args = connection_args(params.page_limit, params.page_cursor.as_deref());
    let conn_args_str = if conn_args.is_empty() {
        String::new()
    } else {
        format!(", {}", conn_args.join(", "))
    };
    let query = format!(
        "query {{ cryptoNews(limit: {}{}) {} }}",
        params.limit, conn_args_str, selection
    );

    info!("Fetching crypto news (limit={})", params.limit);

    let data = match execute_gql_rest(&schema, &query, Variables::default()).await {
        Ok(d) => d,
        Err(resp) => return *resp,
    };
    let paginated = params.page_limit.is_some() || params.page_cursor.is_some();
    let result = unwrap_connection(unwrap_field(data, "cryptoNews"), paginated);
    (StatusCode::OK, Json(result)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query::{Provider, Providers};
    use finance_query_server::{AppState, FeedHub, StreamHub, cache::Cache};
    use std::sync::Arc;

    async fn schema() -> graphql::FinanceSchema {
        let providers = Providers::builder()
            .providers([Provider::CoinGecko])
            .build()
            .await
            .unwrap();
        graphql::build_schema(AppState {
            cache: Cache::new(None).await,
            stream_hub: StreamHub::new(),
            feed_hub: FeedHub::new(),
            providers: Arc::new(providers),
        })
    }

    #[tokio::test]
    async fn a_coin_count_outside_1_to_250_is_a_400() {
        let schema = schema().await;
        for (count, message) in [
            (0, "must be between 1 and 250"),
            (251, "must be at most 250"),
            (500, "must be at most 250"),
        ] {
            let params: CryptoCoinsQuery =
                serde_json::from_value(serde_json::json!({ "count": count })).unwrap();
            let response = get_crypto_coins(Extension(schema.clone()), Query(params))
                .await
                .into_response();
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{count}");
            let body = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(json["status"], 400);
            assert!(
                json["error"].as_str().is_some_and(|m| m.contains(message)),
                "{count}: {json}"
            );
        }
    }

    #[tokio::test]
    async fn graphql_reports_a_bad_coin_count_as_bad_request() {
        let response = schema()
            .await
            .execute("{ cryptoCoins(count: 0) { nodes { id } } }")
            .await;
        let error = &response.errors[0];
        assert!(
            error.message.contains("must be between 1 and 250"),
            "{error:?}"
        );
        let ext = error.extensions.as_ref().unwrap();
        assert_eq!(
            ext.get("code"),
            Some(&async_graphql::Value::from("BAD_REQUEST"))
        );
        assert_eq!(ext.get("status"), Some(&async_graphql::Value::from(400)));
    }

    #[tokio::test]
    async fn graphql_rejects_a_coin_count_above_250_before_the_resolver() {
        let response = schema()
            .await
            .execute("{ cryptoCoins(count: 251) { nodes { id } } }")
            .await;
        let error = &response.errors[0];
        assert!(error.message.contains("must be at most 250"), "{error:?}");
    }
}

//! Custom screener execution and field discovery, shared by the REST
//! `/v2/screeners/custom` and `/v2/screeners/fields` handlers and the GraphQL
//! resolvers so every transport validates a query through the library alone.

use super::{ServiceError, ServiceResult};
use crate::cache::{self, Cache};
use finance_query::finance::{self, CustomScreenerField};
use finance_query::{
    EquityField, FinanceError, FundField, ScreenerFieldInfo, ScreenerQuery, ScreenerQuoteType,
    SortOrder,
};
use serde::Serialize;
use serde_json::Value;

const DISCOVERY_HINT: &str = "GET /v2/screeners/fields?quoteType=equity|mutualfund lists the valid fields, operators and values";

/// A custom screener query as every transport receives it, before the library validates it.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomScreenerSpec {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quote_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub columns: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filter: Option<Value>,
}

fn invalid(reason: impl std::fmt::Display) -> ServiceError {
    Box::new(FinanceError::InvalidParameter {
        param: "query".to_string(),
        reason: format!("{reason}. {DISCOVERY_HINT}"),
    })
}

fn quote_type_of(raw: Option<&str>) -> Result<ScreenerQuoteType, ServiceError> {
    raw.map_or(Ok(ScreenerQuoteType::Equity), |s| {
        s.parse().map_err(invalid)
    })
}

/// Spells a quote type the way the GraphQL enum does; input the library cannot parse passes
/// through so GraphQL rejects it.
pub fn gql_quote_type(raw: Option<String>) -> Option<String> {
    raw.map(|raw| {
        raw.parse::<ScreenerQuoteType>()
            .map_or(raw, |kind| kind.as_str().to_string())
    })
}

/// Spells a sort order the way the GraphQL enum does, like [`gql_quote_type`].
pub fn gql_sort(sort: Option<Value>) -> Option<Value> {
    sort.map(|sort| {
        let order = sort
            .get("order")
            .and_then(|order| serde_json::from_value::<SortOrder>(order.clone()).ok());
        match (order, sort) {
            (Some(order), Value::Object(mut fields)) => {
                fields.insert("order".to_string(), order.as_str().into());
                Value::Object(fields)
            }
            (_, sort) => sort,
        }
    })
}

/// Cache key of a validated query: its canonical serialization, so equal queries share an entry.
pub fn cache_key<F: CustomScreenerField>(query: &ScreenerQuery<F>) -> String {
    let canonical = serde_json::to_string(query).unwrap_or_default();
    Cache::key("screener-custom", &[&canonical])
}

async fn run<F: CustomScreenerField>(cache: &Cache, query: Value) -> ServiceResult {
    let query: ScreenerQuery<F> = serde_json::from_value(query).map_err(invalid)?;
    let key = cache_key(&query);
    cache
        .get_or_fetch(
            &key,
            cache::ttl::MOVERS,
            cache::is_market_open(),
            || async move {
                let page = finance::custom_screener(query).await?;
                serde_json::to_value(page).map_err(|e| Box::new(e) as ServiceError)
            },
        )
        .await
}

pub async fn custom_screener(cache: &Cache, spec: CustomScreenerSpec) -> ServiceResult {
    let kind = quote_type_of(spec.quote_type.as_deref())?;
    let mut query = serde_json::to_value(&spec)?;
    query["quoteType"] = kind.as_str().into();
    match kind {
        ScreenerQuoteType::Equity => run::<EquityField>(cache, query).await,
        ScreenerQuoteType::MutualFund => run::<FundField>(cache, query).await,
        other => Err(invalid(format!(
            "quote type {} has no custom screener",
            other.as_str()
        ))),
    }
}

pub fn screener_fields(quote_type: Option<&str>) -> ServiceResult {
    let kind = quote_type_of(quote_type)?;
    Ok(serde_json::json!({
        "quoteType": kind.as_str(),
        "fields": ScreenerFieldInfo::all(kind),
        "maxSize": ScreenerQuery::<EquityField>::MAX_SIZE,
    }))
}

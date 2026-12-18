use finance_query::{EquityScreenerQuery, FundScreenerQuery};
use finance_query_server::params::CustomScreenerRequest;
use serde_json::{Value, json};

fn json_blocks(markdown: &str) -> Vec<String> {
    markdown
        .split("```json\n")
        .skip(1)
        .filter_map(|rest| rest.split("```").next())
        .map(str::to_string)
        .collect()
}

#[test]
fn every_custom_screener_body_in_the_docs_is_a_valid_query() {
    let page = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../docs/library/screeners.md"
    ))
    .unwrap();
    let mut checked = 0;
    for block in json_blocks(&page) {
        let body: Value = serde_json::from_str(&block).unwrap_or_else(|e| panic!("{e}: {block}"));
        if body.get("filter").is_none() {
            continue;
        }
        let request: CustomScreenerRequest = serde_json::from_value(body).unwrap();
        let query = json!({
            "quoteType": request.quote_type,
            "size": request.size,
            "offset": request.offset,
            "sort": request.sort,
            "columns": request.columns,
            "filter": request.filter,
        });
        let query: Value = query
            .as_object()
            .unwrap()
            .iter()
            .filter(|(_, v)| !v.is_null())
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        if request.quote_type.as_deref() == Some("mutualfund") {
            serde_json::from_value::<FundScreenerQuery>(query).unwrap();
        } else {
            serde_json::from_value::<EquityScreenerQuery>(query.clone())
                .unwrap_or_else(|e| panic!("{e}: {query}"));
        }
        checked += 1;
    }
    assert!(checked >= 2, "{checked} bodies checked");
}

use finance_query_types::Provider;

use crate::init;
use crate::models::corporate::recommendation::{Recommendation, SimilarSymbol};

pub(crate) fn recommendation_from_similar(
    symbol: impl Into<String>,
    provider_id: Option<Provider>,
    items: Vec<SimilarSymbol>,
    limit: Option<u32>,
) -> Recommendation {
    let recommendations = if let Some(limit) = limit {
        items.into_iter().take(limit as usize).collect()
    } else {
        items
    };

    init!(Recommendation {
        symbol: symbol.into(),
        recommendations,
        provider_id,
    })
}

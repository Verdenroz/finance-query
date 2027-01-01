//! Service layer: shared business logic for REST handlers and GraphQL resolvers.
//!
//! Each service function encapsulates cache key construction, TTL selection,
//! and library calls. Returns `serde_json::Value` (matching cache storage format).

pub mod analysis;
pub mod backtest;
pub mod calendar;
pub mod chart;
pub mod commodity_futures;
pub mod crypto;
pub mod edgar;
pub mod events;
pub mod feeds;
pub mod filings;
pub mod financials;
pub mod forex;
pub mod fred;
pub mod holders;
pub mod indicators;
pub mod keyless;
pub mod market;
pub mod market_calendar;
pub mod metadata;
pub mod news;
pub mod options;
pub mod quote;
pub mod risk;
pub mod screener;
pub mod search;
pub mod transcripts;
pub mod treasury;

/// Shared error type for service functions.
pub type ServiceError = Box<dyn std::error::Error + Send + Sync>;

/// Shared result type for service functions.
pub type ServiceResult = Result<serde_json::Value, ServiceError>;

/// Translate a typed library response in place when a target language is set.
#[cfg(feature = "translation")]
pub async fn translate<T: finance_query::translation::Translatable>(
    value: &mut T,
    lang: Option<&str>,
) -> Result<(), ServiceError> {
    if let Some(lang) = lang {
        finance_query::translation::translate(value, lang)
            .await
            .map_err(|e| Box::new(e) as ServiceError)?;
    }
    Ok(())
}

/// No-op when the `translation` feature is disabled.
#[cfg(not(feature = "translation"))]
pub async fn translate<T>(_value: &mut T, _lang: Option<&str>) -> Result<(), ServiceError> {
    Ok(())
}

/// Cache-key segment for a resolved language (`en` when untranslated).
pub fn lang_key(lang: Option<&str>) -> &str {
    lang.unwrap_or("en")
}

/// Whether a quote enrichment fetched everything it could: a symbol the
/// quote endpoint does not know is final, any other failure is transient.
pub fn enrichment_complete<'a>(
    errors: impl IntoIterator<Item = &'a finance_query::SymbolError>,
) -> bool {
    errors
        .into_iter()
        .all(|error| error.category == finance_query::ErrorCategory::NotFound)
}

#[cfg(test)]
mod tests {
    use super::{enrichment_complete, lang_key};

    fn error(category: &str) -> finance_query::SymbolError {
        serde_json::from_value(serde_json::json!({ "category": category, "message": "x" })).unwrap()
    }

    #[test]
    fn an_enrichment_missing_only_unknown_symbols_is_complete() {
        assert!(enrichment_complete(&[error("not_found")]));
        assert!(enrichment_complete(&[]));
    }

    #[test]
    fn an_enrichment_with_a_transient_failure_is_incomplete() {
        assert!(!enrichment_complete(&[
            error("not_found"),
            error("rate_limit")
        ]));
        assert!(!enrichment_complete(&[error("network")]));
    }

    #[test]
    fn untranslated_requests_share_the_en_key() {
        assert_eq!(lang_key(None), "en");
    }

    #[test]
    fn explicit_language_is_kept() {
        assert_eq!(lang_key(Some("fr")), "fr");
    }
}

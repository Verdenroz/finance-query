//! EDGAR parsers exposed to `benches/` through `__bench`.

use finance_query_base::models::filings::EdgarSubmissions;

/// Parse a submissions body into [`EdgarSubmissions`].
pub fn parse_edgar_submissions(body: &str) -> finance_query_base::Result<EdgarSubmissions> {
    Ok(serde_json::from_str::<super::submissions::EdgarSubmissionsDTO>(body)?.into())
}

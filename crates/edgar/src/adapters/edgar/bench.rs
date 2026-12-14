//! EDGAR parsers exposed to `benches/` through `__bench`.

use finance_query_base::models::filings::EdgarSubmissions;

/// Parse a submissions body into [`EdgarSubmissions`].
pub fn parse_edgar_submissions(body: &[u8]) -> finance_query_base::Result<EdgarSubmissions> {
    Ok(serde_json::from_slice::<super::submissions::EdgarSubmissionsDTO>(body)?.into())
}

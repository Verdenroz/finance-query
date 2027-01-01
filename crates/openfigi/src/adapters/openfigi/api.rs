//! Public `openfigi` operations.

use finance_query_base::error::Result;
use finance_query_base::models::discovery::figi::{MappingFilter, SecurityIdKind, SecurityMapping};

/// Resolve a CUSIP to every instrument carrying it.
///
/// Returns an empty list when the identifier is well-formed but matches
/// nothing; a malformed identifier is an error.
pub async fn resolve_cusip(cusip: &str) -> Result<Vec<SecurityMapping>> {
    super::resolve(SecurityIdKind::Cusip, cusip).await
}

/// Resolve an ISIN to every instrument carrying it.
pub async fn resolve_isin(isin: &str) -> Result<Vec<SecurityMapping>> {
    super::resolve(SecurityIdKind::Isin, isin).await
}

/// Resolve a SEDOL to every instrument carrying it.
pub async fn resolve_sedol(sedol: &str) -> Result<Vec<SecurityMapping>> {
    super::resolve(SecurityIdKind::Sedol, sedol).await
}

/// Resolve an identifier of any supported [`SecurityIdKind`].
pub async fn resolve(kind: SecurityIdKind, id: &str) -> Result<Vec<SecurityMapping>> {
    super::resolve(kind, id).await
}

/// Resolve many identifiers of the same kind in as few requests as
/// possible (OpenFIGI accepts 10 per request without a key).
///
/// The result is positional: element `i` answers `ids[i]`, with an empty
/// list where nothing matched.
pub async fn resolve_many(kind: SecurityIdKind, ids: &[&str]) -> Result<Vec<Vec<SecurityMapping>>> {
    super::resolve_many(kind, ids).await
}

/// [`resolve_many`] narrowed to one exchange code, optionally including
/// equities not listed on an exchange. A ticker resolves to its current
/// holder, so check a returned name before trusting it for a delisted company.
pub async fn resolve_many_with(
    kind: SecurityIdKind,
    ids: &[&str],
    filter: &MappingFilter,
) -> Result<Vec<Vec<SecurityMapping>>> {
    super::resolve_many_with(kind, ids, filter).await
}

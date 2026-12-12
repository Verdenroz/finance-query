//! Shared REST helpers used across multiple `handlers/*` domain modules:
//! query-param parsing.

use finance_query::ValueFormat;

/// Resolve an omitted `format` query parameter to the default. An unrecognized
/// value never gets here: `params::value_format` rejects it with a 400.
pub(crate) fn parse_format(f: Option<ValueFormat>) -> ValueFormat {
    f.unwrap_or_default()
}

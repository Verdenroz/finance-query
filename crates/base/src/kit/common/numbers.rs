//! Numeric parsing shared by the macro-data adapters.

/// Parse a string-encoded observation value.
///
/// These APIs encode "no figure published" in-band as a sentinel string rather
/// than as JSON `null`; `missing` lists this API's sentinels, matched
/// case-insensitively. Anything else unparseable is also `None`.
pub fn parse_number(raw: &str, missing: &[&str]) -> Option<f64> {
    let raw = raw.trim();
    if raw.is_empty() || missing.iter().any(|s| raw.eq_ignore_ascii_case(s)) {
        return None;
    }
    raw.parse::<f64>().ok()
}

/// Parse an SEC Central Index Key sent as text, such as `"0000320193"`.
/// Leading zeros are padding; blank, zero or non-numeric text is `None`.
pub fn parse_cik(raw: &str) -> Option<u64> {
    let raw = raw.trim();
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    raw.parse::<u64>().ok().filter(|&cik| cik != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ciks_drop_their_padding() {
        assert_eq!(parse_cik("0000320193"), Some(320_193));
        assert_eq!(parse_cik(" 66740 "), Some(66_740));
        assert_eq!(parse_cik("0000000000"), None);
        assert_eq!(parse_cik(""), None);
        assert_eq!(parse_cik("CIK320193"), None);
    }

    #[test]
    fn sentinels_and_junk_parse_to_none() {
        assert_eq!(parse_number(" 3.5 ", &["-"]), Some(3.5));
        assert_eq!(parse_number("-", &["-"]), None);
        assert_eq!(parse_number("NULL", &["null"]), None);
        assert_eq!(parse_number("", &["null"]), None);
        assert_eq!(parse_number("n/a", &["-"]), None);
    }
}

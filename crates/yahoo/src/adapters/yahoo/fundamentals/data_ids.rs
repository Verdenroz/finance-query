//! Yahoo `dataIdV2` codes for statement fields.
//!
//! Yahoo's timeseries API has started returning some fields empty under their
//! legacy names (`annualTotalRevenue`) while serving them under opaque codes
//! with a period suffix (`EQT07_12M`). Each code here was checked against its
//! legacy series on live annual and quarterly data: many same-named codes
//! differ in sign or scope, so only codes whose values match the legacy field
//! are listed. A code fills only the dates its legacy series lacks.

use finance_query_types::constants::Frequency;
use finance_query_types::constants::fundamental_types::*;

const DATA_IDS: &[(&str, &str)] = &[
    (TOTAL_REVENUE, "EQT07"),
    (GROSS_PROFIT, "EQ46Q"),
    (NET_INTEREST_INCOME, "EQFK8"),
    (INTEREST_INCOME, "EQTCY"),
    (PRETAX_INCOME, "EQHE5"),
    (DILUTED_EPS, "EQ4P8"),
    (BASIC_EPS, "EQBQ4"),
    (DILUTED_AVERAGE_SHARES, "EQAFC"),
    (BASIC_AVERAGE_SHARES, "EQEZO"),
    (TOTAL_ASSETS, "EQYZU"),
    (CASH_AND_CASH_EQUIVALENTS, "EQWXW"),
    (RECEIVABLES, "EQ8PU"),
    (OTHER_CURRENT_ASSETS, "EQEE9"),
    (TOTAL_NON_CURRENT_ASSETS, "EQLPU"),
    (OTHER_NON_CURRENT_ASSETS, "EQULO"),
    (PAYABLES_AND_ACCRUED_EXPENSES, "EQGUG"),
    (LONG_TERM_DEBT, "EQW4W"),
    (LONG_TERM_DEBT_AND_CAPITAL_LEASE_OBLIGATION, "EQJFA"),
    (COMMON_STOCK, "EQT8F"),
    (WORKING_CAPITAL, "EQZSD"),
    (NET_INCOME_FROM_CONTINUING_OPERATIONS, "EQVHZ"),
    (CASH_FLOW_FROM_CONTINUING_INVESTING_ACTIVITIES, "EQBDY"),
    (SALE_OF_BUSINESS, "EQMCA"),
    (CASH_FLOW_FROM_CONTINUING_FINANCING_ACTIVITIES, "EQPNK"),
    (REPURCHASE_OF_CAPITAL_STOCK, "EQB2X"),
    (CASH_DIVIDENDS_PAID, "EQQUA"),
    (EFFECT_OF_EXCHANGE_RATE_CHANGES, "EQ3UP"),
    (CAPITAL_EXPENDITURE_REPORTED, "EQ77V"),
];

/// The `dataIdV2` suffix for a statement frequency: `12M` or `3M`.
pub(crate) fn code_suffix(frequency: Frequency) -> Option<&'static str> {
    match frequency {
        Frequency::Annual => Some("12M"),
        Frequency::Quarterly => Some("3M"),
        _ => None,
    }
}

/// The `dataIdV2` request type for `field` over the period `suffix` names, such
/// as `EQT07_12M` or `EQT07_TTM`, if it has a verified code.
pub(crate) fn code_type(field: &str, suffix: &str) -> Option<String> {
    DATA_IDS
        .iter()
        .find(|(name, _)| *name == field)
        .map(|(_, code)| format!("{code}_{suffix}"))
}

/// The legacy field name a `dataIdV2` response type such as `EQT07_12M` stands for.
pub(crate) fn field_for_code_type(data_type: &str) -> Option<&'static str> {
    let (code, _) = data_type.split_once('_')?;
    DATA_IDS
        .iter()
        .find(|(_, c)| *c == code)
        .map(|(name, _)| *name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_type_appends_the_period_suffix() {
        assert_eq!(code_suffix(Frequency::Annual), Some("12M"));
        assert_eq!(code_suffix(Frequency::Quarterly), Some("3M"));
        assert_eq!(
            code_type(TOTAL_REVENUE, "12M").as_deref(),
            Some("EQT07_12M")
        );
        assert_eq!(
            code_type(TOTAL_REVENUE, "TTM").as_deref(),
            Some("EQT07_TTM")
        );
    }

    #[test]
    fn unverified_fields_have_no_code() {
        assert_eq!(code_type(EBITDA, "12M"), None);
        assert_eq!(code_type(COST_OF_REVENUE, "12M"), None);
    }

    #[test]
    fn code_types_round_trip_to_their_field() {
        for &(field, _) in DATA_IDS {
            for suffix in ["12M", "3M", "TTM"] {
                let wire = code_type(field, suffix).unwrap();
                assert_eq!(field_for_code_type(&wire), Some(field));
            }
        }
        assert_eq!(field_for_code_type("annualTotalRevenue"), None);
    }

    #[test]
    fn every_code_is_a_statement_field() {
        let fields: Vec<&str> = [
            finance_query_types::constants::StatementType::Income,
            finance_query_types::constants::StatementType::Balance,
            finance_query_types::constants::StatementType::CashFlow,
        ]
        .iter()
        .flat_map(|s| s.get_fields().iter().copied())
        .collect();
        for &(field, _) in DATA_IDS {
            assert!(fields.contains(&field), "{field} is not requested");
        }
    }
}

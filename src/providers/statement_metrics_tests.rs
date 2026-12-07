//! Every field a statement table renames exists on the provider's response DTO.

use std::collections::BTreeSet;

use super::Provider;
use super::statement_metrics::source_keys;
use crate::constants::StatementType;

const STATEMENTS: [StatementType; 3] = [
    StatementType::Income,
    StatementType::Balance,
    StatementType::CashFlow,
];

fn dto_keys<T: serde::de::DeserializeOwned + serde::Serialize>() -> BTreeSet<String> {
    let blank: T = serde_json::from_value(serde_json::json!({})).unwrap();
    serde_json::to_value(blank)
        .unwrap()
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect()
}

fn assert_dtos_cover_table(provider: Provider, dtos: [BTreeSet<String>; 3]) {
    for (statement_type, keys) in STATEMENTS.into_iter().zip(dtos) {
        for from in source_keys(provider, statement_type) {
            assert!(keys.contains(from), "{statement_type:?}: {from}");
        }
    }
}

#[cfg(feature = "fmp")]
#[test]
fn fmp_tables_name_real_fields() {
    use finance_query_fmp::adapters::fmp::fundamentals::core::{
        BalanceSheetDTO, CashFlowDTO, IncomeStatementDTO,
    };

    assert_dtos_cover_table(
        Provider::Fmp,
        [
            dto_keys::<IncomeStatementDTO>(),
            dto_keys::<BalanceSheetDTO>(),
            dto_keys::<CashFlowDTO>(),
        ],
    );
}

#[cfg(feature = "massive")]
#[test]
fn massive_tables_name_real_fields() {
    use finance_query_massive::adapters::massive::{
        BalanceSheetDTO, CashFlowStatementDTO, IncomeStatementDTO,
    };

    assert_dtos_cover_table(
        Provider::Massive,
        [
            dto_keys::<IncomeStatementDTO>(),
            dto_keys::<BalanceSheetDTO>(),
            dto_keys::<CashFlowStatementDTO>(),
        ],
    );
}

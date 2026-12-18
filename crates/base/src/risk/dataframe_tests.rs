use super::RiskSummary;
use crate::models::dataframe_test_util::columns;
use serde_json::json;

#[test]
fn risk_summary_columns() {
    let row: RiskSummary = serde_json::from_value(json!({"var95": 1.5, "var99": 1.5, "parametricVar95": 1.5, "cvar95": 1.5, "cvar99": 1.5, "parametricCvar95": 1.5, "maxDrawdown": 1.5, "ulcerIndexPercent": 1.5})).unwrap();
    let expected = [
        "var_95:f64",
        "var_99:f64",
        "parametric_var_95:f64",
        "cvar_95:f64",
        "cvar_99:f64",
        "parametric_cvar_95:f64",
        "omega_ratio:f64",
        "kelly_criterion:f64",
        "sharpe_ratio:f64",
        "sortino_ratio:f64",
        "calmar_ratio:f64",
        "beta:f64",
        "max_drawdown:f64",
        "max_drawdown_recovery_periods:u64",
        "ulcer_index_percent:f64",
        "information_ratio:f64",
        "tracking_error:f64",
    ];
    let df = row.to_dataframe().unwrap();
    assert_eq!(columns(&df), expected);
    assert_eq!(df.height(), 1);

    let empty = <RiskSummary>::vec_to_dataframe(&[]).unwrap();
    assert_eq!(columns(&empty), expected);
    assert_eq!(empty.height(), 0);
}

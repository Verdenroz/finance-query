use finance_query::{EquityField, FundField, ScreenerField};

const DOC: &str = include_str!("../../docs/library/screeners.md");

fn table(bound: &str) -> Vec<[String; 4]> {
    let open = format!("<!-- soothfast:bind finance_query::{bound} -->");
    let body = DOC.split(&open).nth(1).unwrap();
    let body = body.split("<!-- /soothfast:bind -->").next().unwrap();
    body.lines()
        .filter(|l| l.starts_with("| `"))
        .map(|l| {
            let cells: Vec<String> = l
                .replace("\\|", "\u{1}")
                .trim_matches('|')
                .split('|')
                .map(|c| c.trim().trim_matches('`').replace('\u{1}', "|"))
                .collect();
            cells.try_into().unwrap()
        })
        .collect()
}

fn expected<F: ScreenerField>() -> Vec<[String; 4]> {
    F::all()
        .iter()
        .map(|f| {
            let unit = serde_json::to_value(f.unit()).unwrap();
            [
                format!("{f:?}"),
                f.name().to_string(),
                unit.as_str().unwrap().to_string(),
                f.description().to_string(),
            ]
        })
        .collect()
}

#[test]
fn the_equity_field_table_lists_every_field() {
    assert_eq!(table("EquityField"), expected::<EquityField>());
}

#[test]
fn the_fund_field_table_lists_every_field() {
    assert_eq!(table("FundField"), expected::<FundField>());
}

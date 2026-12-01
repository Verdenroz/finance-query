use super::{Table, rename};

pub(super) const INCOME: Table = &[
    rename("researchDevelopment", "research_and_development"),
    rename(
        "sellingGeneralAdministrative",
        "selling_general_and_administration",
    ),
    rename("totalOperatingExpenses", "operating_expense"),
    rename("totalOtherIncomeExpenseNet", "other_income_expense"),
    rename("incomeBeforeTax", "pretax_income"),
    rename("incomeTaxExpense", "tax_provision"),
    rename(
        "netIncomeFromContinuingOps",
        "net_income_from_continuing_operation_net_minority_interest",
    ),
    rename(
        "netIncomeApplicableToCommonShares",
        "net_income_common_stockholders",
    ),
];

pub(super) const BALANCE: Table = &[
    rename("cash", "cash_and_cash_equivalents"),
    rename("netReceivables", "receivables"),
    rename("totalCurrentAssets", "current_assets"),
    rename("longTermInvestments", "investments_and_advances"),
    rename("propertyPlantEquipment", "net_ppe"),
    rename("goodWill", "goodwill"),
    rename("intangibleAssets", "other_intangible_assets"),
    rename("shortLongTermDebt", "current_debt"),
    rename("otherCurrentLiab", "other_current_liabilities"),
    rename("totalCurrentLiabilities", "current_liabilities"),
    rename("totalLiab", "total_liabilities_net_minority_interest"),
    rename("otherLiab", "other_non_current_liabilities"),
    rename("totalStockholderEquity", "stockholders_equity"),
    rename("capitalSurplus", "additional_paid_in_capital"),
    rename("netTangibleAssets", "tangible_book_value"),
];

// `ChangesinCash` is the time-series spelling; the rest are quoteSummary names.
pub(super) const CASHFLOW: Table = &[
    rename("ChangesinCash", "changes_in_cash"),
    rename("changeInCash", "changes_in_cash"),
    rename("netIncome", "net_income_from_continuing_operations"),
    rename("depreciation", "depreciation_and_amortization"),
    rename(
        "changeToAccountReceivables",
        "changes_in_account_receivables",
    ),
    rename("changeToInventory", "change_in_inventory"),
    rename("totalCashFromOperatingActivities", "operating_cash_flow"),
    rename("capitalExpenditures", "capital_expenditure"),
    rename("investments", "net_investment_purchase_and_sale"),
    rename(
        "otherCashflowsFromInvestingActivities",
        "net_other_investing_changes",
    ),
    rename(
        "totalCashflowsFromInvestingActivities",
        "investing_cash_flow",
    ),
    rename("dividendsPaid", "cash_dividends_paid"),
    rename("netBorrowings", "net_issuance_payments_of_debt"),
    rename("issuanceOfStock", "common_stock_issuance"),
    rename("repurchaseOfStock", "common_stock_payments"),
    rename(
        "otherCashflowsFromFinancingActivities",
        "net_other_financing_charges",
    ),
    rename("totalCashFromFinancingActivities", "financing_cash_flow"),
    rename("effectOfExchangeRate", "effect_of_exchange_rate_changes"),
];

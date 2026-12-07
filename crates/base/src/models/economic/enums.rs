//! Closed vocabularies on economic series and Treasury auction rows.

use crate::models::wire_enum::wire_enum;

wire_enum! {
    /// How often an economic series publishes a new observation.
    SeriesFrequency, unknown = "Unknown" {
        /// One observation per day.
        Daily => "Daily" / "daily",
        /// One observation per week.
        Weekly => "Weekly" / "weekly",
        /// One observation every two weeks.
        Biweekly => "Biweekly" / "biweekly",
        /// One observation per month.
        Monthly => "Monthly" / "monthly",
        /// One observation per quarter.
        Quarterly => "Quarterly" / "quarterly",
        /// One observation every six months.
        Semiannual => "Semiannual" / "semiannual",
        /// One observation per year.
        Annual => "Annual" / "annual",
    }
}

wire_enum! {
    /// The class of a US Treasury security.
    TreasurySecurityType, unknown = "Unknown" {
        /// A bill.
        Bill => "Bill" / "bill",
        /// A note.
        Note => "Note" / "note",
        /// A bond, the longest-dated coupon security.
        Bond => "Bond" / "bond",
        /// A cash management bill.
        CashManagementBill => "CMB" / "cash_management_bill",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_provider_spellings_and_falls_back_to_unknown() {
        assert_eq!("annual".parse(), Ok(SeriesFrequency::Annual));
        assert_eq!(
            "Weekly, Ending Friday".parse(),
            Ok(SeriesFrequency::Unknown)
        );
        assert_eq!("CMB".parse(), Ok(TreasurySecurityType::CashManagementBill));
    }
}

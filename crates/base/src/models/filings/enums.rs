//! Closed vocabularies on insider, institutional and congressional trade rows.

use crate::models::wire_enum::wire_enum;

wire_enum! {
    /// The SEC transaction code of a Form 3, 4 or 5 line.
    ///
    /// Serializes as the filed one-letter code.
    TransactionCode, unknown = "UNKNOWN" {
        /// `P`: open market or private purchase.
        Purchase => "P" / "purchase",
        /// `S`: open market or private sale.
        Sale => "S" / "sale",
        /// `V`: transaction voluntarily reported earlier than required.
        VoluntaryReport => "V" / "voluntary_report",
        /// `A`: grant, award or other acquisition.
        Award => "A" / "award",
        /// `D`: disposition back to the issuer.
        DispositionToIssuer => "D" / "disposition_to_issuer",
        /// `F`: payment of exercise price or tax by delivering securities.
        TaxWithholding => "F" / "tax_withholding",
        /// `I`: discretionary transaction.
        Discretionary => "I" / "discretionary",
        /// `M`: exercise or conversion of a derivative security.
        Exercise => "M" / "exercise",
        /// `C`: conversion of a derivative security.
        Conversion => "C" / "conversion",
        /// `E`: expiration of a short derivative position.
        ShortExpiration => "E" / "short_expiration",
        /// `H`: expiration or cancellation of a long derivative position.
        LongExpiration => "H" / "long_expiration",
        /// `O`: exercise of an out-of-the-money derivative.
        OutOfMoneyExercise => "O" / "out_of_money_exercise",
        /// `X`: exercise of an in-the-money derivative.
        InMoneyExercise => "X" / "in_money_exercise",
        /// `G`: bona fide gift.
        Gift => "G" / "gift",
        /// `L`: small acquisition.
        SmallAcquisition => "L" / "small_acquisition",
        /// `W`: acquisition or disposition by will or inheritance.
        Inheritance => "W" / "inheritance",
        /// `Z`: deposit into or withdrawal from a voting trust.
        VotingTrust => "Z" / "voting_trust",
        /// `J`: other acquisition or disposition.
        Other => "J" / "other",
        /// `K`: equity swap or similar hedging transaction.
        EquitySwap => "K" / "equity_swap",
        /// `U`: disposition in a change of control.
        Tender => "U" / "tender",
    }
}

wire_enum! {
    /// Whether an insider transaction acquired or disposed of securities.
    AcquiredDisposed, unknown = "UNKNOWN" {
        /// `A`: shares were acquired.
        Acquired => "A" / "acquired",
        /// `D`: shares were disposed of.
        Disposed => "D" / "disposed",
    }
}

wire_enum! {
    /// Whether a 13F position's amount counts shares or principal.
    ShareType, unknown = "UNKNOWN" {
        /// `SH`: a share count.
        Shares => "SH" / "shares",
        /// `PRN`: a principal amount.
        Principal => "PRN" / "principal",
    }
}

wire_enum! {
    /// The chamber of Congress a legislator sits in.
    Chamber, unknown = "Unknown" {
        /// The House of Representatives.
        House => "House" / "house",
        /// The Senate.
        Senate => "Senate" / "senate",
    }
}

wire_enum! {
    /// The kind of a congressional stock trade.
    TradeType, unknown = "Unknown" {
        /// A purchase.
        Purchase => "Purchase" / "purchase",
        /// A sale of an unspecified extent.
        Sale => "Sale" / "sale",
        /// A sale of the entire position.
        SaleFull => "Sale (Full)" / "sale_full",
        /// A sale of part of the position.
        SalePartial => "Sale (Partial)" / "sale_partial",
        /// An exchange.
        Exchange => "Exchange" / "exchange",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_filed_spellings_and_falls_back_to_unknown() {
        assert_eq!("p".parse(), Ok(TransactionCode::Purchase));
        assert_eq!("Q".parse(), Ok(TransactionCode::Unknown));
        assert_eq!("sale (partial)".parse(), Ok(TradeType::SalePartial));
        assert_eq!(serde_json::to_value(ShareType::Principal).unwrap(), "PRN");
    }
}

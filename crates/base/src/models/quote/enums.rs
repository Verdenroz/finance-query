//! Closed vocabularies Yahoo sends as strings on quote responses.

/// Defines an enum that reads its wire string in any case, with or without
/// underscores, and writes the canonical spelling. A string outside the table
/// reads as `Unknown`, so a new upstream value never fails a response.
macro_rules! wire_enum {
    (
        $(#[$meta:meta])*
        $name:ident, unknown = $unknown:literal { $($(#[$vmeta:meta])* $variant:ident => $wire:literal / $frame:literal),+ $(,)? }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[non_exhaustive]
        pub enum $name {
            $($(#[$vmeta])* $variant,)+
            /// A value this version of the library does not know.
            #[default]
            Unknown,
        }

        impl $name {
            /// The spelling this value has on the wire.
            pub fn as_str(&self) -> &'static str {
                match self {
                    $(Self::$variant => $wire,)+
                    Self::Unknown => $unknown,
                }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl std::str::FromStr for $name {
            type Err = std::convert::Infallible;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                match s {
                    $($wire => return Ok(Self::$variant),)+
                    _ => {}
                }
                $(if same_word(s, $wire) {
                    return Ok(Self::$variant);
                })+
                Ok(Self::Unknown)
            }
        }

        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                struct WireVisitor;

                impl serde::de::Visitor<'_> for WireVisitor {
                    type Value = $name;

                    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        f.write_str("a string")
                    }

                    fn visit_str<E: serde::de::Error>(self, s: &str) -> Result<$name, E> {
                        Ok(s.parse().unwrap_or($name::Unknown))
                    }
                }

                deserializer.deserialize_str(WireVisitor)
            }
        }

        finance_query_types::impl_frame_enum!($name {
            $($variant => $frame,)+
            Unknown => "unknown",
        });
    };
}

fn same_word(a: &str, b: &str) -> bool {
    let mut a = a.bytes().filter(|c| *c != b'_');
    let mut b = b.bytes().filter(|c| *c != b'_');
    loop {
        match (a.next(), b.next()) {
            (None, None) => return true,
            (Some(x), Some(y)) if x.eq_ignore_ascii_case(&y) => {}
            _ => return false,
        }
    }
}

wire_enum! {
    /// The kind of instrument a quote describes.
    ///
    /// REST responses and the price stream share this type. It serializes as
    /// Yahoo's REST spelling (`MUTUALFUND`, not `MUTUAL_FUND`).
    QuoteType, unknown = "UNKNOWN" {
        /// No instrument type.
        None => "NONE" / "none",
        /// An alternate symbol for another instrument.
        AltSymbol => "ALTSYMBOL" / "alt_symbol",
        /// A stream keep-alive, not an instrument.
        Heartbeat => "HEARTBEAT" / "heartbeat",
        /// A stock.
        Equity => "EQUITY" / "equity",
        /// A market index.
        Index => "INDEX" / "index",
        /// A mutual fund.
        MutualFund => "MUTUALFUND" / "mutual_fund",
        /// A money market fund.
        MoneyMarket => "MONEYMARKET" / "money_market",
        /// An option contract.
        Option => "OPTION" / "option",
        /// A currency pair.
        Currency => "CURRENCY" / "currency",
        /// A warrant.
        Warrant => "WARRANT" / "warrant",
        /// A bond.
        Bond => "BOND" / "bond",
        /// A futures contract.
        Future => "FUTURE" / "future",
        /// An exchange-traded fund.
        Etf => "ETF" / "etf",
        /// A commodity.
        Commodity => "COMMODITY" / "commodity",
        /// A quote from an electronic communication network.
        EcnQuote => "ECNQUOTE" / "ecn_quote",
        /// A cryptocurrency.
        Cryptocurrency => "CRYPTOCURRENCY" / "cryptocurrency",
        /// An economic indicator.
        Indicator => "INDICATOR" / "indicator",
        /// An industry aggregate.
        Industry => "INDUSTRY" / "industry",
    }
}

wire_enum! {
    /// The trading session a market is in.
    MarketState, unknown = "UNKNOWN" {
        /// Before pre-market trading opens.
        PrePre => "PREPRE" / "pre_pre",
        /// Pre-market trading.
        Pre => "PRE" / "pre",
        /// The regular session.
        Regular => "REGULAR" / "regular",
        /// After-hours trading.
        Post => "POST" / "post",
        /// After after-hours trading closes.
        PostPost => "POSTPOST" / "post_post",
        /// The market is closed.
        Closed => "CLOSED" / "closed",
    }
}

wire_enum! {
    /// The consensus analyst recommendation.
    RecommendationKey, unknown = "unknown" {
        /// Strong buy.
        StrongBuy => "strong_buy" / "strong_buy",
        /// Buy.
        Buy => "buy" / "buy",
        /// Hold.
        Hold => "hold" / "hold",
        /// Underperform.
        Underperform => "underperform" / "underperform",
        /// Sell.
        Sell => "sell" / "sell",
        /// No recommendation.
        None => "none" / "none",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_any_case_and_the_old_stream_spelling() {
        let read = |s: &str| serde_json::from_value::<QuoteType>(s.into()).unwrap();
        assert_eq!(read("MUTUALFUND"), QuoteType::MutualFund);
        assert_eq!(read("MUTUAL_FUND"), QuoteType::MutualFund);
        assert_eq!(read("equity"), QuoteType::Equity);
        assert_eq!(read("ETF"), QuoteType::Etf);
    }

    #[test]
    fn writes_the_rest_spelling() {
        assert_eq!(
            serde_json::to_value(QuoteType::MutualFund).unwrap(),
            "MUTUALFUND"
        );
        assert_eq!(
            serde_json::to_value(MarketState::PostPost).unwrap(),
            "POSTPOST"
        );
        assert_eq!(
            serde_json::to_value(RecommendationKey::StrongBuy).unwrap(),
            "strong_buy"
        );
        assert_eq!(QuoteType::Cryptocurrency.to_string(), "CRYPTOCURRENCY");
    }

    #[test]
    fn a_new_upstream_value_reads_as_unknown() {
        let quote_type: QuoteType = serde_json::from_value("TOKENIZED_EQUITY".into()).unwrap();
        assert_eq!(quote_type, QuoteType::Unknown);
        let state: MarketState = serde_json::from_value("HALTED".into()).unwrap();
        assert_eq!(state, MarketState::Unknown);
        assert_eq!(
            "sideways".parse::<RecommendationKey>(),
            Ok(RecommendationKey::Unknown)
        );
    }

    #[test]
    fn recommendation_keys_keep_their_underscore() {
        assert_eq!("strong_buy".parse(), Ok(RecommendationKey::StrongBuy));
        assert_eq!("STRONG_BUY".parse(), Ok(RecommendationKey::StrongBuy));
        assert_eq!("buy".parse(), Ok(RecommendationKey::Buy));
    }
}

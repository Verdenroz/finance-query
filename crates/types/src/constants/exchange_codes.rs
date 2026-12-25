/// Typed exchange code for screener queries.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExchangeCode {
    // ── US Equity ─────────────────────────────────────────────────────────
    /// NYSE American / AMEX ("ASE")
    Ase,
    /// OTC Bulletin Board ("BTS")
    Bts,
    /// NASDAQ Capital Market ("NCM")
    Ncm,
    /// NASDAQ Global Market ("NGM")
    Ngm,
    /// NASDAQ Global Select Market ("NMS"), primary NASDAQ tier
    Nms,
    /// New York Stock Exchange ("NYQ")
    Nyq,
    /// NYSE Arca ("PCX")
    Pcx,
    /// OTC Pink Sheets / OTC Markets ("PNK")
    Pnk,
    // ── US Funds ──────────────────────────────────────────────────────────
    /// NASDAQ: used for US mutual funds ("NAS")
    Nas,
    // ── International ─────────────────────────────────────────────────────
    /// Australian Securities Exchange ("ASX")
    Asx,
    /// Bombay Stock Exchange ("BSE")
    Bse,
    /// Hong Kong Stock Exchange ("HKG")
    Hkg,
    /// Japan Exchange Group, Tokyo Stock Exchange listings ("JPX")
    Jpx,
    /// KOSDAQ ("KOE")
    Koe,
    /// Korea Exchange, KOSPI listings ("KSC")
    Ksc,
    /// London Stock Exchange ("LSE")
    Lse,
    /// National Stock Exchange of India ("NSI")
    Nsi,
    /// Shanghai Stock Exchange ("SHH")
    Shh,
    /// Shenzhen Stock Exchange ("SHZ")
    Shz,
    /// Toronto Stock Exchange ("TOR")
    Tor,
    /// XETRA / Deutsche Börse ("GER")
    Ger,
}

impl ExchangeCode {
    /// Every variant, in declaration order.
    pub fn all() -> &'static [ExchangeCode] {
        &[
            ExchangeCode::Ase,
            ExchangeCode::Bts,
            ExchangeCode::Ncm,
            ExchangeCode::Ngm,
            ExchangeCode::Nms,
            ExchangeCode::Nyq,
            ExchangeCode::Pcx,
            ExchangeCode::Pnk,
            ExchangeCode::Nas,
            ExchangeCode::Asx,
            ExchangeCode::Bse,
            ExchangeCode::Hkg,
            ExchangeCode::Jpx,
            ExchangeCode::Koe,
            ExchangeCode::Ksc,
            ExchangeCode::Lse,
            ExchangeCode::Nsi,
            ExchangeCode::Shh,
            ExchangeCode::Shz,
            ExchangeCode::Tor,
            ExchangeCode::Ger,
        ]
    }

    /// Returns the exchange code string used by Yahoo Finance.
    pub fn as_str(self) -> &'static str {
        match self {
            ExchangeCode::Ase => "ASE",
            ExchangeCode::Bts => "BTS",
            ExchangeCode::Ncm => "NCM",
            ExchangeCode::Ngm => "NGM",
            ExchangeCode::Nms => "NMS",
            ExchangeCode::Nyq => "NYQ",
            ExchangeCode::Pcx => "PCX",
            ExchangeCode::Pnk => "PNK",
            ExchangeCode::Nas => "NAS",
            ExchangeCode::Asx => "ASX",
            ExchangeCode::Bse => "BSE",
            ExchangeCode::Hkg => "HKG",
            ExchangeCode::Jpx => "JPX",
            ExchangeCode::Koe => "KOE",
            ExchangeCode::Ksc => "KSC",
            ExchangeCode::Lse => "LSE",
            ExchangeCode::Nsi => "NSI",
            ExchangeCode::Shh => "SHH",
            ExchangeCode::Shz => "SHZ",
            ExchangeCode::Tor => "TOR",
            ExchangeCode::Ger => "GER",
        }
    }
}

impl From<ExchangeCode> for String {
    fn from(v: ExchangeCode) -> Self {
        v.as_str().to_string()
    }
}

impl std::str::FromStr for ExchangeCode {
    type Err = crate::ParseEnumError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::all()
            .iter()
            .find(|code| code.as_str().eq_ignore_ascii_case(s))
            .copied()
            .ok_or_else(|| crate::ParseEnumError::new("ExchangeCode", s))
    }
}

impl serde::Serialize for ExchangeCode {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> serde::Deserialize<'de> for ExchangeCode {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::ExchangeCode;

    #[test]
    fn tokyo_and_korea_use_the_codes_yahoo_reports() {
        assert_eq!("JPX".parse::<ExchangeCode>().unwrap(), ExchangeCode::Jpx);
        assert_eq!("KSC".parse::<ExchangeCode>().unwrap(), ExchangeCode::Ksc);
        assert_eq!("KOE".parse::<ExchangeCode>().unwrap(), ExchangeCode::Koe);
        assert!("TYO".parse::<ExchangeCode>().is_err());
        assert!("KRX".parse::<ExchangeCode>().is_err());
    }
}

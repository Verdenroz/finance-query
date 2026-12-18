//! Calendar-date parsing and serde helpers for provider payloads.

use std::collections::BTreeMap;
use std::fmt;
use std::marker::PhantomData;

use chrono::NaiveDate;
use serde::Deserialize;
use serde::de::{self, DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};

/// The leading `YYYY-MM-DD` of `value`, ignoring any time suffix.
pub fn parse_date(value: &str) -> Option<NaiveDate> {
    let b = value.as_bytes().get(..10)?;
    let digit = |i: usize| {
        let d = b[i].wrapping_sub(b'0');
        (d < 10).then_some(i32::from(d))
    };
    if b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let year = digit(0)? * 1000 + digit(1)? * 100 + digit(2)? * 10 + digit(3)?;
    let month = digit(5)? * 10 + digit(6)?;
    let day = digit(8)? * 10 + digit(9)?;
    NaiveDate::from_ymd_opt(year, month as u32, day as u32)
}

/// Epoch seconds of an RFC 3339 timestamp such as `2024-11-01T16:30:00.000Z`.
pub fn parse_instant(value: &str) -> Option<i64> {
    utc_stamp(value).or_else(|| {
        chrono::DateTime::parse_from_rfc3339(value)
            .ok()
            .map(|t| t.timestamp())
    })
}

/// The common `YYYY-MM-DDTHH:MM:SS[.fff]Z` form, read without chrono's format parser.
fn utc_stamp(value: &str) -> Option<i64> {
    let b = value.as_bytes();
    if b.len() < 20 || b[10] != b'T' || b[13] != b':' || b[16] != b':' || b[b.len() - 1] != b'Z' {
        return None;
    }
    let fraction = &b[19..b.len() - 1];
    if let Some((&dot, digits)) = fraction.split_first()
        && (dot != b'.' || digits.is_empty() || !digits.iter().all(u8::is_ascii_digit))
    {
        return None;
    }
    let pair = |i: usize| {
        let (tens, ones) = (b[i].wrapping_sub(b'0'), b[i + 1].wrapping_sub(b'0'));
        (tens < 10 && ones < 10).then(|| i64::from(tens) * 10 + i64::from(ones))
    };
    let (hour, minute, second) = (pair(11)?, pair(14)?, pair(17)?);
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    Some(midnight_epoch(parse_date(value)?) + hour * 3600 + minute * 60 + second)
}

/// Epoch seconds of `date` at UTC midnight.
pub fn midnight_epoch(date: NaiveDate) -> i64 {
    date.and_time(chrono::NaiveTime::MIN).and_utc().timestamp()
}

/// The UTC calendar day that `seconds` since the epoch falls on.
pub fn epoch_day_of(seconds: i64) -> Option<NaiveDate> {
    const UNIX_EPOCH_DAYS_FROM_CE: i64 = 719_163;
    let days = seconds.div_euclid(86_400) + UNIX_EPOCH_DAYS_FROM_CE;
    NaiveDate::from_num_days_from_ce_opt(i32::try_from(days).ok()?)
}

struct IsoDate;

impl Visitor<'_> for IsoDate {
    type Value = NaiveDate;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a YYYY-MM-DD date")
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
        parse_date(value).ok_or_else(|| E::invalid_value(de::Unexpected::Str(value), &self))
    }
}

/// Serde `with` module for a required `YYYY-MM-DD` date.
pub mod iso_date {
    use chrono::NaiveDate;
    use serde::{Deserializer, Serializer};

    /// Writes the date as `YYYY-MM-DD`.
    pub fn serialize<S: Serializer>(date: &NaiveDate, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(date)
    }

    /// Reads a `YYYY-MM-DD` date, ignoring any time suffix.
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<NaiveDate, D::Error> {
        deserializer.deserialize_str(super::IsoDate)
    }
}

struct IsoDay(NaiveDate);

impl<'de> Deserialize<'de> for IsoDay {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_str(IsoDate).map(IsoDay)
    }
}

/// Deserializes an optional `YYYY-MM-DD` date; malformed values are an error.
pub fn iso_date_opt<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<NaiveDate>, D::Error> {
    Ok(Option::<IsoDay>::deserialize(deserializer)?.map(|IsoDay(date)| date))
}

struct IsoDates;

impl<'de> Visitor<'de> for IsoDates {
    type Value = Vec<NaiveDate>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a list of YYYY-MM-DD dates")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut dates = Vec::with_capacity(seq.size_hint().unwrap_or(0));
        while let Some(IsoDay(date)) = seq.next_element()? {
            dates.push(date);
        }
        Ok(dates)
    }
}

/// Deserializes a list of `YYYY-MM-DD` dates.
pub fn iso_date_vec<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<NaiveDate>, D::Error> {
    deserializer.deserialize_seq(IsoDates)
}

struct IsoDateKeyed<V>(PhantomData<V>);

impl<'de, V: Deserialize<'de>> Visitor<'de> for IsoDateKeyed<V> {
    type Value = BTreeMap<NaiveDate, V>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a map keyed by YYYY-MM-DD dates")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut out = BTreeMap::new();
        while let Some(IsoDay(date)) = map.next_key()? {
            out.insert(date, map.next_value()?);
        }
        Ok(out)
    }
}

impl<'de, V: Deserialize<'de>> DeserializeSeed<'de> for IsoDateKeyed<V> {
    type Value = BTreeMap<NaiveDate, V>;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_map(self)
    }
}

struct NamedIsoDateKeyed<V>(PhantomData<V>);

impl<'de, V: Deserialize<'de>> Visitor<'de> for NamedIsoDateKeyed<V> {
    type Value = BTreeMap<String, BTreeMap<NaiveDate, V>>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a map of maps keyed by YYYY-MM-DD dates")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut out = BTreeMap::new();
        while let Some(name) = map.next_key()? {
            out.insert(name, map.next_value_seed(IsoDateKeyed(PhantomData))?);
        }
        Ok(out)
    }
}

/// Deserializes named rows of values keyed by `YYYY-MM-DD` dates.
pub fn named_iso_date_keyed<'de, D: Deserializer<'de>, V: Deserialize<'de>>(
    deserializer: D,
) -> Result<BTreeMap<String, BTreeMap<NaiveDate, V>>, D::Error> {
    deserializer.deserialize_map(NamedIsoDateKeyed(PhantomData))
}

struct LenientDate;

impl<'de> Visitor<'de> for LenientDate {
    type Value = Option<NaiveDate>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a date string or null")
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
        Ok(parse_date(value))
    }

    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_some<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_any(self)
    }

    fn visit_i64<E: de::Error>(self, _: i64) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_u64<E: de::Error>(self, _: u64) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
        Ok(None)
    }
}

/// Deserializes an optional date; null, empty and malformed values become `None`.
pub fn lenient_date<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<NaiveDate>, D::Error> {
    deserializer.deserialize_any(LenientDate)
}

struct LenientDates;

impl<'de> Visitor<'de> for LenientDates {
    type Value = Vec<Option<NaiveDate>>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a list of date strings")
    }

    fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut dates = Vec::with_capacity(seq.size_hint().unwrap_or(0));
        while let Some(date) = seq.next_element_seed(LenientDateSeed)? {
            dates.push(date);
        }
        Ok(dates)
    }

    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(Vec::new())
    }

    fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(Vec::new())
    }
}

struct LenientDateSeed;

impl<'de> de::DeserializeSeed<'de> for LenientDateSeed {
    type Value = Option<NaiveDate>;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        lenient_date(deserializer)
    }
}

/// Deserializes a list of dates that stays index-aligned with its sibling lists; each
/// unparseable entry becomes `None` and a null list becomes empty.
pub fn lenient_date_vec<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<Option<NaiveDate>>, D::Error> {
    deserializer.deserialize_any(LenientDates)
}

struct LenientInstant;

impl<'de> Visitor<'de> for LenientInstant {
    type Value = Option<i64>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("an RFC 3339 timestamp or null")
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
        Ok(parse_instant(value))
    }

    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(None)
    }
}

/// Deserializes an optional RFC 3339 timestamp as epoch seconds; null, empty and malformed
/// values become `None`.
pub fn lenient_instant<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<i64>, D::Error> {
    deserializer.deserialize_any(LenientInstant)
}

/// Serde `with` module for a date carried on the wire as UTC-midnight epoch seconds.
pub mod epoch_day {
    use chrono::NaiveDate;
    use serde::{Deserialize, Deserializer, Serializer};

    /// Writes the date as the epoch seconds of its UTC midnight.
    pub fn serialize<S: Serializer>(date: &NaiveDate, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_i64(super::midnight_epoch(*date))
    }

    /// Reads epoch seconds as the UTC calendar day they fall on.
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<NaiveDate, D::Error> {
        let seconds = i64::deserialize(deserializer)?;
        super::epoch_day_of(seconds)
            .ok_or_else(|| serde::de::Error::custom("epoch seconds out of range"))
    }
}

/// [`epoch_day`] for an optional date.
pub mod epoch_day_opt {
    use chrono::NaiveDate;
    use serde::{Deserialize, Deserializer, Serializer};

    /// Writes the date as UTC-midnight epoch seconds, or null.
    pub fn serialize<S: Serializer>(
        date: &Option<NaiveDate>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_some(&date.map(super::midnight_epoch))
    }

    /// Reads epoch seconds as the UTC calendar day they fall on; null and `0` are `None`.
    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<NaiveDate>, D::Error> {
        let seconds = Option::<i64>::deserialize(deserializer)?;
        seconds
            .filter(|&seconds| seconds != 0)
            .map(|seconds| {
                super::epoch_day_of(seconds)
                    .ok_or_else(|| serde::de::Error::custom("epoch seconds out of range"))
            })
            .transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instants_match_chrono_on_every_form() {
        let chrono = |v: &str| {
            chrono::DateTime::parse_from_rfc3339(v)
                .ok()
                .map(|t| t.timestamp())
        };
        for value in [
            "2026-05-29T22:30:27.000Z",
            "2026-05-29T22:30:27Z",
            "2024-02-29T00:00:00.5Z",
            "2026-05-29T22:30:27+02:00",
            "2026-05-29T24:00:00Z",
            "2026-05-29T22:30:27.Z",
            "2026-13-01T00:00:00Z",
            "2026-05-29 22:30:27Z",
            "",
        ] {
            assert_eq!(parse_instant(value), chrono(value), "{value}");
        }
    }

    #[test]
    fn lenient_instants_become_none_when_blank() {
        #[derive(serde::Deserialize)]
        struct At(#[serde(deserialize_with = "lenient_instant")] Option<i64>);
        let at: Vec<At> =
            serde_json::from_str(r#"["1970-01-01T00:01:00.000Z", "", null]"#).unwrap();
        assert_eq!(
            at.iter().map(|a| a.0).collect::<Vec<_>>(),
            [Some(60), None, None]
        );
    }

    #[derive(serde::Deserialize)]
    struct Row {
        #[serde(default, deserialize_with = "lenient_date")]
        day: Option<NaiveDate>,
        #[serde(default, deserialize_with = "lenient_date_vec")]
        days: Vec<Option<NaiveDate>>,
    }

    #[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug)]
    struct Expiry {
        #[serde(with = "epoch_day")]
        at: NaiveDate,
    }

    fn day(y: i32, m: u32, d: u32) -> Option<NaiveDate> {
        NaiveDate::from_ymd_opt(y, m, d)
    }

    #[test]
    fn leading_day_is_parsed() {
        assert_eq!(parse_date("2024-01-02"), day(2024, 1, 2));
        assert_eq!(parse_date("2024-01-02T16:30:00Z"), day(2024, 1, 2));
        assert_eq!(parse_date("2024-02-30"), None);
        assert_eq!(parse_date("2024-1-2"), None);
        assert_eq!(parse_date(""), None);
    }

    #[test]
    fn malformed_dates_are_rejected() {
        for value in [
            "2024-0-02",
            "2024-13-01",
            "2024-02-30",
            "2023-02-29",
            "2024/01/02",
            "2024-01-0x",
            "x024-01-02",
            "2024-01-",
            "20240102",
            "２０２４-01-02",
            "-024-01-02",
        ] {
            assert_eq!(parse_date(value), None, "{value}");
        }
        assert_eq!(parse_date("2024-02-29"), day(2024, 2, 29));
        assert_eq!(parse_date("2024-01-02 09:30:00"), day(2024, 1, 2));
    }

    #[test]
    fn epoch_days_match_the_calendar() {
        assert_eq!(epoch_day_of(0), day(1970, 1, 1));
        assert_eq!(epoch_day_of(-1), day(1969, 12, 31));
        assert_eq!(epoch_day_of(1_735_689_600), day(2025, 1, 1));
        assert_eq!(epoch_day_of(1_735_775_999), day(2025, 1, 1));
        assert_eq!(epoch_day_of(i64::MAX), None);
    }

    #[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug)]
    struct Required {
        #[serde(with = "iso_date")]
        at: NaiveDate,
    }

    #[test]
    fn required_dates_round_trip_and_reject_malformed_text() {
        let row: Required = serde_json::from_str(r#"{"at": "2024-01-02"}"#).unwrap();
        assert_eq!(Some(row.at), day(2024, 1, 2));
        assert_eq!(
            serde_json::to_string(&row).unwrap(),
            r#"{"at":"2024-01-02"}"#
        );
        for json in [
            r#"{"at": "2024-13-01"}"#,
            r#"{"at": "soon"}"#,
            r#"{"at": 7}"#,
        ] {
            assert!(serde_json::from_str::<Required>(json).is_err(), "{json}");
        }
    }

    #[test]
    fn lenient_fields_never_error() {
        let row: Row = serde_json::from_str(
            r#"{"day": "2024-01-02", "days": ["2024-01-02", "", null, 7, "bad"]}"#,
        )
        .unwrap();
        assert_eq!(row.day, day(2024, 1, 2));
        assert_eq!(row.days, vec![day(2024, 1, 2), None, None, None, None]);
        for json in [
            r#"{"day": ""}"#,
            r#"{"day": null}"#,
            r#"{"day": 5}"#,
            r#"{}"#,
        ] {
            let row: Row = serde_json::from_str(json).unwrap();
            assert_eq!(row.day, None);
        }
        let row: Row = serde_json::from_str(r#"{"days": null}"#).unwrap();
        assert!(row.days.is_empty());
    }

    #[test]
    fn epoch_day_round_trips_utc_midnight() {
        let expiry = Expiry {
            at: NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
        };
        let json = serde_json::to_string(&expiry).unwrap();
        assert_eq!(json, r#"{"at":1735689600}"#);
        assert_eq!(serde_json::from_str::<Expiry>(&json).unwrap(), expiry);
        let midday: Expiry = serde_json::from_str(r#"{"at":1735732800}"#).unwrap();
        assert_eq!(midday, expiry);
    }
}

//! GraphQL type for real-time price streaming updates.

use async_graphql::{Enum, InputObject, SimpleObject};
use finance_query::streaming::{AlertConditionKind, AlertEvent, AlertRule, PriceUpdate};
use serde::Deserialize;

use crate::graphql::types::scalars::EpochMillis;

/// A real-time price update from the streaming WebSocket, mirroring `PriceUpdate`.
#[derive(SimpleObject, Deserialize, Debug, Clone)]
#[graphql(rename_fields = "camelCase")]
#[serde(rename_all = "camelCase")]
pub struct GqlPriceUpdate {
    pub symbol: String,
    pub price: Option<f64>,
    pub timestamp_ms: Option<EpochMillis>,
    pub currency: Option<String>,
    pub exchange: Option<String>,
    pub quote_type: String,
    pub market_hours: Option<String>,
    pub change_percent: Option<f64>,
    pub day_volume: Option<f64>,
    pub day_high: Option<f64>,
    pub day_low: Option<f64>,
    pub change: Option<f64>,
    pub short_name: Option<String>,
    pub expiration: Option<i64>,
    pub open_price: Option<f64>,
    pub previous_close: Option<f64>,
    pub strike: Option<f64>,
    pub underlying_symbol: Option<String>,
    pub open_interest: Option<f64>,
    pub option_type: Option<String>,
    pub mini_option: Option<bool>,
    pub last_size: Option<f64>,
    pub bid: Option<f64>,
    pub bid_size: Option<f64>,
    pub ask: Option<f64>,
    pub ask_size: Option<f64>,
    pub price_hint: Option<i32>,
    /// 24-hour traded volume in the quote currency (`currency`); null when the provider
    /// reports only base-asset volume.
    #[graphql(name = "volume24h")]
    pub volume_24h: Option<f64>,
    pub volume_all_currencies: Option<f64>,
    pub from_currency: Option<String>,
    pub last_market: Option<String>,
    pub circulating_supply: Option<f64>,
    pub market_cap: Option<f64>,
}

impl From<PriceUpdate> for GqlPriceUpdate {
    fn from(u: PriceUpdate) -> Self {
        Self {
            symbol: u.symbol,
            price: u.price,
            timestamp_ms: u.timestamp_ms.map(EpochMillis),
            currency: u.currency,
            exchange: u.exchange,
            quote_type: u.quote_type.to_string(),
            market_hours: u.market_hours.map(|m| m.to_string()),
            change_percent: u.change_percent,
            day_volume: u.day_volume,
            day_high: u.day_high,
            day_low: u.day_low,
            change: u.change,
            short_name: u.short_name,
            expiration: u
                .expiration
                .map(|d| d.and_time(chrono::NaiveTime::MIN).and_utc().timestamp()),
            open_price: u.open_price,
            previous_close: u.previous_close,
            strike: u.strike,
            underlying_symbol: u.underlying_symbol,
            open_interest: u.open_interest,
            option_type: u.option_type.map(|t| t.to_string()),
            mini_option: u.mini_option,
            last_size: u.last_size,
            bid: u.bid,
            bid_size: u.bid_size,
            ask: u.ask,
            ask_size: u.ask_size,
            price_hint: u.price_hint.map(i32::from),
            volume_24h: u.volume_24h,
            volume_all_currencies: u.volume_all_currencies,
            from_currency: u.from_currency,
            last_market: u.last_market,
            circulating_supply: u.circulating_supply,
            market_cap: u.market_cap,
        }
    }
}

/// Threshold predicate for a price alert subscription.
///
/// Mirrors [`AlertConditionKind`] one-for-one; the `From` impls below are
/// exhaustive both ways, so a new library predicate fails to compile here
/// instead of silently degrading.
#[derive(Enum, Copy, Clone, Eq, PartialEq, Debug)]
#[graphql(rename_items = "SCREAMING_SNAKE_CASE")]
pub enum GqlAlertConditionKind {
    /// Price moved from at-or-below `value` to above it.
    CrossesAbove,
    /// Price moved from at-or-above `value` to below it.
    CrossesBelow,
    /// Price is above `value`.
    PriceAbove,
    /// Price is below `value`.
    PriceBelow,
    /// Percent change is at or above `value`.
    PercentChangeAbove,
    /// Percent change is at or below `value`.
    PercentChangeBelow,
    /// Day volume is at or above `value`.
    VolumeAbove,
}

/// One alert rule supplied by a subscriber.
#[derive(InputObject, Clone, Debug)]
#[graphql(rename_fields = "camelCase")]
pub struct GqlAlertRuleInput {
    /// Symbol to watch.
    pub symbol: String,
    /// Predicate to evaluate.
    pub condition: GqlAlertConditionKind,
    /// Threshold the predicate compares against.
    pub value: f64,
    /// Fire every time the condition becomes true again (default: once).
    #[graphql(default = false)]
    pub repeat: bool,
}

impl From<GqlAlertConditionKind> for AlertConditionKind {
    fn from(kind: GqlAlertConditionKind) -> Self {
        match kind {
            GqlAlertConditionKind::CrossesAbove => Self::CrossesAbove,
            GqlAlertConditionKind::CrossesBelow => Self::CrossesBelow,
            GqlAlertConditionKind::PriceAbove => Self::PriceAbove,
            GqlAlertConditionKind::PriceBelow => Self::PriceBelow,
            GqlAlertConditionKind::PercentChangeAbove => Self::PercentChangeAbove,
            GqlAlertConditionKind::PercentChangeBelow => Self::PercentChangeBelow,
            GqlAlertConditionKind::VolumeAbove => Self::VolumeAbove,
        }
    }
}

impl From<AlertConditionKind> for GqlAlertConditionKind {
    fn from(kind: AlertConditionKind) -> Self {
        match kind {
            AlertConditionKind::CrossesAbove => Self::CrossesAbove,
            AlertConditionKind::CrossesBelow => Self::CrossesBelow,
            AlertConditionKind::PriceAbove => Self::PriceAbove,
            AlertConditionKind::PriceBelow => Self::PriceBelow,
            AlertConditionKind::PercentChangeAbove => Self::PercentChangeAbove,
            AlertConditionKind::PercentChangeBelow => Self::PercentChangeBelow,
            AlertConditionKind::VolumeAbove => Self::VolumeAbove,
        }
    }
}

impl From<GqlAlertRuleInput> for AlertRule {
    fn from(input: GqlAlertRuleInput) -> Self {
        let condition = AlertConditionKind::from(input.condition).with_value(input.value);
        let rule = AlertRule::new(
            crate::stream_symbol(&input.symbol).unwrap_or_default(),
            condition,
        );
        if input.repeat { rule.repeating() } else { rule }
    }
}

/// A fired price alert.
#[derive(SimpleObject, Debug, Clone)]
#[graphql(rename_fields = "camelCase")]
pub struct GqlAlertEvent {
    /// Which predicate fired.
    pub condition: GqlAlertConditionKind,
    /// Threshold the predicate compared against.
    pub threshold: f64,
    /// Last price seen before this tick.
    pub previous_price: Option<f64>,
    /// The full triggering tick.
    pub update: GqlPriceUpdate,
}

impl From<AlertEvent> for GqlAlertEvent {
    fn from(event: AlertEvent) -> Self {
        Self {
            condition: event.condition.kind().into(),
            threshold: event.condition.threshold(),
            previous_price: event.previous_price,
            update: GqlPriceUpdate::from(event.update),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query::streaming::AlertCondition;

    #[test]
    fn price_update_enums_use_their_serde_spellings() {
        for (quote_type, market_hours, option_type) in [
            ("MUTUALFUND", "PRE_MARKET", "CALL"),
            ("ECNQUOTE", "EXTENDED_HOURS_MARKET", "PUT"),
        ] {
            let update: PriceUpdate = serde_json::from_value(serde_json::json!({
                "symbol": "AAPL",
                "quoteType": quote_type,
                "marketHours": market_hours,
                "optionType": option_type,
            }))
            .unwrap();
            let gql = GqlPriceUpdate::from(update);
            assert_eq!(gql.quote_type, quote_type);
            assert_eq!(gql.market_hours.as_deref(), Some(market_hours));
            assert_eq!(gql.option_type.as_deref(), Some(option_type));
        }
    }

    #[test]
    fn rule_symbols_are_normalised_like_ticks() {
        let mut rule = input(GqlAlertConditionKind::CrossesAbove, 1.0, false);
        rule.symbol = " aapl ".into();
        assert_eq!(AlertRule::from(rule).symbol, "AAPL");
    }

    fn input(condition: GqlAlertConditionKind, value: f64, repeat: bool) -> GqlAlertRuleInput {
        GqlAlertRuleInput {
            symbol: "AAPL".into(),
            condition,
            value,
            repeat,
        }
    }

    #[test]
    fn rule_input_maps_onto_library_conditions() {
        let rule: AlertRule = input(GqlAlertConditionKind::CrossesAbove, 150.0, false).into();
        assert_eq!(rule.symbol, "AAPL");
        assert_eq!(rule.condition, AlertCondition::CrossesAbove(150.0));
        assert!(!rule.repeat);

        let repeating: AlertRule = input(GqlAlertConditionKind::PriceBelow, 10.0, true).into();
        assert!(repeating.repeat);
        assert_eq!(repeating.condition, AlertCondition::PriceBelow(10.0));
    }

    #[test]
    fn volume_thresholds_round_trip_through_the_float_input() {
        let rule: AlertRule = input(GqlAlertConditionKind::VolumeAbove, 1_000.0, false).into();
        assert_eq!(rule.condition, AlertCondition::VolumeAbove(1_000.0));
        assert_eq!(
            (
                GqlAlertConditionKind::from(rule.condition.kind()),
                rule.condition.threshold()
            ),
            (GqlAlertConditionKind::VolumeAbove, 1_000.0)
        );
    }
}

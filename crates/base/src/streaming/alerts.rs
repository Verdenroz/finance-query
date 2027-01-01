//! Threshold-triggered alerting over a price subscription.
//!
//! Consumers that only care about specific crossings would otherwise receive
//! every tick and filter client-side. [`AlertEvaluator`] moves that predicate
//! next to the stream; [`AlertStream`] wraps it as a `Stream` adapter so it
//! composes with any `Stream<Item = Result<PriceUpdate>>` rather than being
//! welded to one transport.

use std::collections::{HashMap, VecDeque};
use std::pin::Pin;
use std::str::FromStr;
use std::task::{Context, Poll};

use futures::stream::Stream;
use serde::{Deserialize, Serialize};

use super::update::PriceUpdate;
use crate::error::{FinanceError, Result};

/// A predicate over incoming price ticks.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub enum AlertCondition {
    /// Price moved from at-or-below the threshold to above it.
    CrossesAbove(f64),
    /// Price moved from at-or-above the threshold to below it.
    CrossesBelow(f64),
    /// Price is above the threshold (fires on the first matching tick).
    PriceAbove(f64),
    /// Price is below the threshold (fires on the first matching tick).
    PriceBelow(f64),
    /// Percent change from the previous close is at or above the threshold.
    /// Never fires on a Massive price stream, which sets no percent change.
    PercentChangeAbove(f64),
    /// Percent change from the previous close is at or below the threshold.
    /// Never fires on a Massive price stream, which sets no percent change.
    PercentChangeBelow(f64),
    /// Day volume is at or above the threshold.
    VolumeAbove(f64),
}

/// Which predicate an [`AlertCondition`] applies, without its threshold.
///
/// Deliberately exhaustive (no `#[non_exhaustive]`): transports that
/// project a condition onto a flat `kind` + `value` pair must fail to compile
/// when a predicate is added, rather than silently degrading it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AlertConditionKind {
    /// See [`AlertCondition::CrossesAbove`].
    CrossesAbove,
    /// See [`AlertCondition::CrossesBelow`].
    CrossesBelow,
    /// See [`AlertCondition::PriceAbove`].
    PriceAbove,
    /// See [`AlertCondition::PriceBelow`].
    PriceBelow,
    /// See [`AlertCondition::PercentChangeAbove`].
    PercentChangeAbove,
    /// See [`AlertCondition::PercentChangeBelow`].
    PercentChangeBelow,
    /// See [`AlertCondition::VolumeAbove`].
    VolumeAbove,
}

impl AlertConditionKind {
    /// Pair this predicate with a threshold to get a usable condition.
    pub fn with_value(self, value: f64) -> AlertCondition {
        match self {
            Self::CrossesAbove => AlertCondition::CrossesAbove(value),
            Self::CrossesBelow => AlertCondition::CrossesBelow(value),
            Self::PriceAbove => AlertCondition::PriceAbove(value),
            Self::PriceBelow => AlertCondition::PriceBelow(value),
            Self::PercentChangeAbove => AlertCondition::PercentChangeAbove(value),
            Self::PercentChangeBelow => AlertCondition::PercentChangeBelow(value),
            Self::VolumeAbove => AlertCondition::VolumeAbove(value),
        }
    }

    /// Wire name of this predicate (`"crossesAbove"`, …).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CrossesAbove => "crossesAbove",
            Self::CrossesBelow => "crossesBelow",
            Self::PriceAbove => "priceAbove",
            Self::PriceBelow => "priceBelow",
            Self::PercentChangeAbove => "percentChangeAbove",
            Self::PercentChangeBelow => "percentChangeBelow",
            Self::VolumeAbove => "volumeAbove",
        }
    }
}

impl std::fmt::Display for AlertConditionKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

finance_query_types::impl_frame_enum!(AlertConditionKind {
    CrossesAbove => "crosses_above",
    CrossesBelow => "crosses_below",
    PriceAbove => "price_above",
    PriceBelow => "price_below",
    PercentChangeAbove => "percent_change_above",
    PercentChangeBelow => "percent_change_below",
    VolumeAbove => "volume_above",
});

impl FromStr for AlertConditionKind {
    type Err = FinanceError;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "crossesAbove" => Ok(Self::CrossesAbove),
            "crossesBelow" => Ok(Self::CrossesBelow),
            "priceAbove" => Ok(Self::PriceAbove),
            "priceBelow" => Ok(Self::PriceBelow),
            "percentChangeAbove" => Ok(Self::PercentChangeAbove),
            "percentChangeBelow" => Ok(Self::PercentChangeBelow),
            "volumeAbove" => Ok(Self::VolumeAbove),
            other => Err(FinanceError::invalid_parameter(
                "condition",
                format!("unknown alert condition: {other}"),
            )),
        }
    }
}

impl AlertCondition {
    /// Which predicate this condition applies.
    pub fn kind(&self) -> AlertConditionKind {
        match *self {
            Self::CrossesAbove(_) => AlertConditionKind::CrossesAbove,
            Self::CrossesBelow(_) => AlertConditionKind::CrossesBelow,
            Self::PriceAbove(_) => AlertConditionKind::PriceAbove,
            Self::PriceBelow(_) => AlertConditionKind::PriceBelow,
            Self::PercentChangeAbove(_) => AlertConditionKind::PercentChangeAbove,
            Self::PercentChangeBelow(_) => AlertConditionKind::PercentChangeBelow,
            Self::VolumeAbove(_) => AlertConditionKind::VolumeAbove,
        }
    }

    /// Threshold this condition compares against.
    pub fn threshold(&self) -> f64 {
        match *self {
            Self::CrossesAbove(t)
            | Self::CrossesBelow(t)
            | Self::PriceAbove(t)
            | Self::PriceBelow(t)
            | Self::PercentChangeAbove(t)
            | Self::PercentChangeBelow(t) => t,
            Self::VolumeAbove(t) => t,
        }
    }

    /// Whether the condition holds for this tick, `None` when the tick lacks
    /// the field the condition reads.
    ///
    /// `previous` is the last price seen for the symbol; crossing conditions
    /// need it and never fire on the first tick of a symbol.
    fn holds(&self, update: &PriceUpdate, previous: Option<f64>) -> Option<bool> {
        let price = update.price;
        match *self {
            Self::CrossesAbove(t) => price.map(|p| previous.is_some_and(|q| q <= t) && p > t),
            Self::CrossesBelow(t) => price.map(|p| previous.is_some_and(|q| q >= t) && p < t),
            Self::PriceAbove(t) => price.map(|p| p > t),
            Self::PriceBelow(t) => price.map(|p| p < t),
            Self::PercentChangeAbove(t) => update.change_percent.map(|c| c >= t),
            Self::PercentChangeBelow(t) => update.change_percent.map(|c| c <= t),
            Self::VolumeAbove(t) => update.day_volume.map(|v| v >= t),
        }
    }
}

/// A symbol paired with the condition that should trigger an alert.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct AlertRule {
    /// Symbol this rule watches, matched against `PriceUpdate::symbol` as
    /// [`AlertEvaluator::evaluate`] describes.
    pub symbol: String,
    /// Predicate to evaluate.
    pub condition: AlertCondition,
    /// Fire repeatedly (re-arming whenever the condition stops holding)
    /// instead of once.
    pub repeat: bool,
}

impl AlertRule {
    /// A one-shot rule: fires the first time the condition holds.
    pub fn new(symbol: impl Into<String>, condition: AlertCondition) -> Self {
        Self {
            symbol: symbol.into(),
            condition,
            repeat: false,
        }
    }

    /// Fire every time the condition becomes true again.
    pub fn repeating(mut self) -> Self {
        self.repeat = true;
        self
    }
}

/// A fired alert, carrying the tick that triggered it.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct AlertEvent {
    /// Condition that fired.
    pub condition: AlertCondition,
    /// Last price seen before this tick, if any.
    pub previous_price: Option<f64>,
    /// The full triggering tick.
    pub update: PriceUpdate,
}

#[cfg(feature = "dataframe")]
impl AlertEvent {
    /// Converts the event to a single-row polars DataFrame.
    ///
    /// Columns are `symbol`, `previous_price`, then the other columns of
    /// [`PriceUpdate`] as `update_{column}`, then
    /// `condition_kind` (an enum of [`AlertConditionKind`] in snake_case). The condition's
    /// threshold is not in the frame.
    pub fn to_dataframe(&self) -> polars::prelude::PolarsResult<polars::prelude::DataFrame> {
        Self::vec_to_dataframe(std::slice::from_ref(self))
    }

    /// Converts a slice of events to one DataFrame with the columns of
    /// [`to_dataframe`](Self::to_dataframe).
    pub fn vec_to_dataframe(
        items: &[Self],
    ) -> polars::prelude::PolarsResult<polars::prelude::DataFrame> {
        use polars::prelude::*;

        let updates: Vec<PriceUpdate> = items.iter().map(|item| item.update.clone()).collect();
        let update = PriceUpdate::vec_to_dataframe(&updates)?;
        let symbol = update.column("symbol")?.clone();
        let mut update = update.drop("symbol")?;
        let names: Vec<String> = update
            .get_column_names()
            .iter()
            .map(|name| format!("update_{name}"))
            .collect();
        update.set_column_names(&names)?;

        let head = DataFrame::new(
            items.len(),
            vec![
                symbol,
                Series::new(
                    "previous_price".into(),
                    items.iter().map(|i| i.previous_price).collect::<Vec<_>>(),
                )
                .into(),
            ],
        )?;
        let kinds: Vec<_> = items.iter().map(|i| i.condition.kind()).collect();
        let kind =
            crate::__dataframe::enum_column("condition_kind".into(), kinds.iter().map(Some))?;
        let mut frame = head.hstack(update.columns())?;
        frame.with_column(kind)?;
        Ok(frame)
    }
}

/// Per-rule firing state.
struct RuleState {
    /// The rule with `symbol` in the form ticks are matched under; see
    /// [`with_alert_key`].
    rule: AlertRule,
    /// The symbol as given, when folding changed it.
    original: Option<String>,
    /// `false` after firing; a repeating rule re-arms when the condition
    /// stops holding, a one-shot rule never does.
    armed: bool,
}

impl RuleState {
    fn new(mut rule: AlertRule) -> Self {
        let key = with_alert_key(&rule.symbol, |key| {
            (key != rule.symbol).then(|| key.to_string())
        });
        let original = key.map(|key| std::mem::replace(&mut rule.symbol, key));
        Self {
            rule,
            original,
            armed: true,
        }
    }

    fn symbol(&self) -> &str {
        self.original.as_deref().unwrap_or(&self.rule.symbol)
    }
}

/// Evaluates [`AlertRule`]s against a price feed, tracking the per-symbol
/// history that crossing conditions need.
///
/// Exposed so consumers that already own a price stream (the server's shared
/// hub, for instance) can apply alerts without re-wrapping the stream.
pub struct AlertEvaluator {
    rules: Vec<RuleState>,
    /// Last price of each symbol a rule watches: a shared feed carries far
    /// more than these, and untracked ids must not accumulate history.
    last_price: HashMap<String, Option<f64>>,
}

impl AlertEvaluator {
    /// Build an evaluator from a rule set.
    pub fn new(rules: impl IntoIterator<Item = AlertRule>) -> Self {
        let rules: Vec<RuleState> = rules.into_iter().map(RuleState::new).collect();
        Self {
            last_price: rules
                .iter()
                .map(|s| (s.rule.symbol.clone(), None))
                .collect(),
            rules,
        }
    }

    /// Distinct symbols referenced by the rule set, in first-seen order.
    pub fn symbols(&self) -> Vec<String> {
        let mut symbols: Vec<String> = Vec::new();
        for state in &self.rules {
            if !symbols.iter().any(|symbol| symbol == state.symbol()) {
                symbols.push(state.symbol().to_string());
            }
        }
        symbols
    }

    /// `true` once every rule has fired and none can fire again.
    pub fn is_exhausted(&self) -> bool {
        self.rules
            .iter()
            .all(|state| !state.armed && !state.rule.repeat)
    }

    /// Feed one tick, returning the alerts it triggered.
    ///
    /// A rule matches a tick whatever the case of either symbol and whichever
    /// pair separator (`EUR/USD`, `EUR-USD`) or index prefix (`I:SPX`, `SPX`)
    /// each uses. A preferred share keeps its case, so `TpC` never matches `TPC`.
    pub fn evaluate(&mut self, update: &PriceUpdate) -> Vec<AlertEvent> {
        with_alert_key(&update.symbol, |key| self.evaluate_key(key, update))
    }

    fn evaluate_key(&mut self, key: &str, update: &PriceUpdate) -> Vec<AlertEvent> {
        let Some(last) = self.last_price.get_mut(key) else {
            return Vec::new();
        };
        let previous = *last;
        let mut fired = Vec::new();

        for state in self.rules.iter_mut() {
            if state.rule.symbol != key {
                continue;
            }
            let Some(holds) = state.rule.condition.holds(update, previous) else {
                continue;
            };
            if holds && state.armed {
                state.armed = false;
                // A tick almost always fires one rule; skip the 4-slot first allocation.
                fired.reserve_exact(usize::from(fired.is_empty()));
                fired.push(AlertEvent {
                    condition: state.rule.condition,
                    previous_price: previous,
                    update: update.clone(),
                });
            } else if !holds && state.rule.repeat {
                state.armed = true;
            }
        }

        if update.price.is_some() {
            *last = update.price;
        }
        fired
    }
}

/// Run `f` on `symbol` folded to the form alerts match under: ASCII case and
/// the pair separator `/` fold, and a leading `I:` index prefix drops. A
/// preferred share (`TpC`: uppercase root, `p`, uppercase series) keeps its
/// case. Folds on the stack, so a tick costs no allocation.
fn with_alert_key<R>(symbol: &str, f: impl FnOnce(&str) -> R) -> R {
    const BUF: usize = 64;
    let bytes = symbol.as_bytes();
    let prefixed = matches!(bytes, [b'I' | b'i', b':', _, ..]);
    if !prefixed
        && bytes.len() <= BUF
        && !bytes.iter().any(|&c| c.is_ascii_lowercase() || c == b'/')
    {
        return f(symbol);
    }
    let body = if prefixed { &symbol[2..] } else { symbol };
    let keep_case = body.as_bytes().contains(&b'p') && is_preferred_share(body);
    let fold = |c: u8| match c {
        b'/' => b'-',
        c if keep_case => c,
        c => c.to_ascii_uppercase(),
    };
    let mut buf = [0u8; BUF];
    let folded = buf.get_mut(..body.len()).and_then(|slot| {
        for (out, c) in slot.iter_mut().zip(body.bytes()) {
            *out = fold(c);
        }
        std::str::from_utf8(slot).ok()
    });
    match folded {
        Some(key) => f(key),
        None => f(&body
            .chars()
            .map(|c| {
                if c.is_ascii() {
                    char::from(fold(c as u8))
                } else {
                    c
                }
            })
            .collect::<String>()),
    }
}

/// `true` for a preferred-share ticker such as `TpC` or `ABRp`.
fn is_preferred_share(symbol: &str) -> bool {
    symbol.split_once('p').is_some_and(|(root, series)| {
        !root.is_empty()
            && root.bytes().all(|b| b.is_ascii_uppercase())
            && series.bytes().all(|b| b.is_ascii_uppercase())
    })
}

/// A `Stream<Item = Result<AlertEvent>>` over any price stream.
///
/// An error from the price stream is passed through unchanged.
pub struct AlertStream<S> {
    inner: S,
    evaluator: AlertEvaluator,
    pending: VecDeque<AlertEvent>,
}

impl<S> AlertStream<S> {
    /// Wrap `inner`, evaluating `rules` against every tick it yields.
    pub fn new(inner: S, rules: impl IntoIterator<Item = AlertRule>) -> Self {
        Self {
            inner,
            evaluator: AlertEvaluator::new(rules),
            pending: VecDeque::new(),
        }
    }
}

impl<S> Stream for AlertStream<S>
where
    S: Stream<Item = Result<PriceUpdate>> + Unpin,
{
    type Item = Result<AlertEvent>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        loop {
            if let Some(event) = this.pending.pop_front() {
                return Poll::Ready(Some(Ok(event)));
            }
            match Pin::new(&mut this.inner).poll_next(cx) {
                Poll::Ready(Some(Ok(update))) => {
                    this.pending.extend(this.evaluator.evaluate(&update));
                }
                Poll::Ready(Some(Err(e))) => return Poll::Ready(Some(Err(e))),
                Poll::Ready(None) => return Poll::Ready(None),
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}

/// Adds [`alerts`](AlertExt::alerts) to every price stream.
///
/// # Example
///
/// ```no_run
/// use finance_query::streaming::{AlertCondition, AlertExt, AlertRule, PriceStream};
/// use futures::StreamExt;
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// let mut alerts = PriceStream::subscribe(["AAPL"])
///     .await?
///     .alerts([AlertRule::new("AAPL", AlertCondition::CrossesAbove(200.0))]);
///
/// while let Some(alert) = alerts.next().await {
///     let alert = alert?;
///     println!("{} crossed at {:?}", alert.update.symbol, alert.update.price);
/// }
/// # Ok(())
/// # }
/// ```
pub trait AlertExt: Stream<Item = Result<PriceUpdate>> + Sized + Unpin {
    /// Yield only the ticks that trigger one of `rules`.
    fn alerts(self, rules: impl IntoIterator<Item = AlertRule>) -> AlertStream<Self> {
        AlertStream::new(self, rules)
    }
}

impl<S> AlertExt for S where S: Stream<Item = Result<PriceUpdate>> + Sized + Unpin {}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt;

    fn tick(symbol: &str, price: f64) -> PriceUpdate {
        PriceUpdate {
            symbol: symbol.to_string(),
            price: Some(price),
            ..Default::default()
        }
    }

    fn priceless(symbol: &str) -> PriceUpdate {
        PriceUpdate {
            symbol: symbol.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn crossing_needs_a_previous_price() {
        let mut evaluator =
            AlertEvaluator::new([AlertRule::new("AAPL", AlertCondition::CrossesAbove(150.0))]);

        // First tick is already above the threshold but has no history.
        assert!(evaluator.evaluate(&tick("AAPL", 155.0)).is_empty());
    }

    #[test]
    fn crossing_fires_once_on_the_upward_move() {
        let mut evaluator =
            AlertEvaluator::new([AlertRule::new("AAPL", AlertCondition::CrossesAbove(150.0))]);

        assert!(evaluator.evaluate(&tick("AAPL", 149.0)).is_empty());
        let fired = evaluator.evaluate(&tick("AAPL", 151.0));
        assert_eq!(fired.len(), 1);
        assert_eq!(fired[0].previous_price, Some(149.0));

        // One-shot: no repeat while it stays above, and none on a re-cross.
        assert!(evaluator.evaluate(&tick("AAPL", 152.0)).is_empty());
        assert!(evaluator.evaluate(&tick("AAPL", 148.0)).is_empty());
        assert!(evaluator.evaluate(&tick("AAPL", 153.0)).is_empty());
        assert!(evaluator.is_exhausted());
    }

    #[test]
    fn repeating_rules_rearm_when_the_condition_clears() {
        let mut evaluator =
            AlertEvaluator::new([
                AlertRule::new("AAPL", AlertCondition::CrossesAbove(150.0)).repeating()
            ]);

        evaluator.evaluate(&tick("AAPL", 149.0));
        assert_eq!(evaluator.evaluate(&tick("AAPL", 151.0)).len(), 1);
        assert!(evaluator.evaluate(&tick("AAPL", 152.0)).is_empty());
        // Falls back below (clearing the condition), then crosses again.
        assert!(evaluator.evaluate(&tick("AAPL", 148.0)).is_empty());
        assert_eq!(evaluator.evaluate(&tick("AAPL", 151.0)).len(), 1);
        assert!(!evaluator.is_exhausted());
    }

    #[test]
    fn crossing_below_is_symmetric() {
        let mut evaluator =
            AlertEvaluator::new([AlertRule::new("AAPL", AlertCondition::CrossesBelow(100.0))]);
        evaluator.evaluate(&tick("AAPL", 101.0));
        assert_eq!(evaluator.evaluate(&tick("AAPL", 99.0)).len(), 1);
    }

    #[test]
    fn level_and_metric_conditions_fire_without_history() {
        let mut level =
            AlertEvaluator::new([AlertRule::new("AAPL", AlertCondition::PriceAbove(10.0))]);
        assert_eq!(level.evaluate(&tick("AAPL", 11.0)).len(), 1);

        let mut pct = AlertEvaluator::new([AlertRule::new(
            "AAPL",
            AlertCondition::PercentChangeAbove(5.0),
        )]);
        let mut update = tick("AAPL", 11.0);
        update.change_percent = Some(6.0);
        assert_eq!(pct.evaluate(&update).len(), 1);

        let mut vol =
            AlertEvaluator::new([AlertRule::new("AAPL", AlertCondition::VolumeAbove(1_000.0))]);
        let mut update = tick("AAPL", 11.0);
        update.day_volume = Some(1_500.0);
        assert_eq!(vol.evaluate(&update).len(), 1);
    }

    #[test]
    fn priceless_ticks_fire_no_rule_and_keep_the_crossing_history() {
        let mut evaluator = AlertEvaluator::new([
            AlertRule::new("AAPL", AlertCondition::PriceBelow(10.0)),
            AlertRule::new("AAPL", AlertCondition::CrossesBelow(150.0)),
        ]);
        assert!(evaluator.evaluate(&tick("AAPL", 151.0)).is_empty());
        assert!(evaluator.evaluate(&priceless("AAPL")).is_empty());

        let fired = evaluator.evaluate(&tick("AAPL", 149.0));
        assert_eq!(fired.len(), 1);
        assert_eq!(fired[0].previous_price, Some(151.0));
    }

    #[test]
    fn priceless_ticks_still_feed_volume_and_percent_rules() {
        let mut evaluator = AlertEvaluator::new([
            AlertRule::new("AAPL", AlertCondition::VolumeAbove(1_000_000.0)),
            AlertRule::new("AAPL", AlertCondition::PercentChangeAbove(1.0)),
        ]);
        let mut update = priceless("AAPL");
        update.day_volume = Some(2_000_000.0);
        let fired = evaluator.evaluate(&update);
        assert_eq!(fired.len(), 1);
        assert_eq!(fired[0].condition, AlertCondition::VolumeAbove(1_000_000.0));
    }

    #[test]
    fn a_tick_missing_the_field_does_not_rearm_a_repeating_rule() {
        let mut evaluator = AlertEvaluator::new([
            AlertRule::new("AAPL", AlertCondition::VolumeAbove(1_000.0)).repeating(),
            AlertRule::new("AAPL", AlertCondition::PercentChangeAbove(5.0)).repeating(),
            AlertRule::new("AAPL", AlertCondition::PercentChangeBelow(-5.0)).repeating(),
        ]);
        let mut up = priceless("AAPL");
        up.day_volume = Some(1_500.0);
        up.change_percent = Some(6.0);
        let mut down = priceless("AAPL");
        down.change_percent = Some(-6.0);

        assert_eq!(evaluator.evaluate(&up).len(), 2);
        assert_eq!(evaluator.evaluate(&down).len(), 1);
        assert!(evaluator.evaluate(&priceless("AAPL")).is_empty());
        assert!(evaluator.evaluate(&down).is_empty());
        let fired = evaluator.evaluate(&up);
        assert_eq!(fired.len(), 1);
        assert_eq!(fired[0].condition, AlertCondition::PercentChangeAbove(5.0));
    }

    fn fires(rule: &str, tick_symbol: &str) -> bool {
        let mut evaluator =
            AlertEvaluator::new([AlertRule::new(rule, AlertCondition::PriceAbove(1.0))]);
        !evaluator.evaluate(&tick(tick_symbol, 2.0)).is_empty()
    }

    #[test]
    fn rules_fire_on_any_spelling_of_their_symbol() {
        for (rule, tick) in [
            ("EUR/USD", "EUR/USD"),
            ("EUR-USD", "EUR/USD"),
            ("EUR/USD", "EUR-USD"),
            ("aapl", "AAPL"),
            ("AAPL", "aapl"),
            ("SPX", "I:SPX"),
            ("I:SPX", "SPX"),
            ("TpC", "TpC"),
        ] {
            assert!(fires(rule, tick), "{rule} on {tick}");
        }
    }

    #[test]
    fn a_preferred_share_stays_apart_from_its_uppercase_ticker() {
        assert!(!fires("TpC", "TPC"));
        assert!(!fires("TPC", "TpC"));
        assert!(!fires("tpc", "TpC"));
    }

    #[test]
    fn crossing_history_is_shared_across_spellings() {
        let mut evaluator =
            AlertEvaluator::new([AlertRule::new("eur/usd", AlertCondition::CrossesAbove(1.1))]);
        assert!(evaluator.evaluate(&tick("EUR-USD", 1.0)).is_empty());
        assert_eq!(evaluator.evaluate(&tick("EUR/USD", 1.2)).len(), 1);
    }

    #[test]
    fn rules_only_see_their_own_symbol() {
        let mut evaluator = AlertEvaluator::new([
            AlertRule::new("AAPL", AlertCondition::PriceAbove(10.0)),
            AlertRule::new("NVDA", AlertCondition::PriceAbove(10.0)),
        ]);
        let fired = evaluator.evaluate(&tick("NVDA", 20.0));
        assert_eq!(fired.len(), 1);
        assert_eq!(fired[0].update.symbol, "NVDA");
        assert_eq!(evaluator.symbols(), vec!["AAPL", "NVDA"]);
    }

    #[test]
    fn rules_firing_on_one_tick_return_in_rule_order() {
        let mut evaluator = AlertEvaluator::new([
            AlertRule::new("AAPL", AlertCondition::PriceAbove(30.0)),
            AlertRule::new("AAPL", AlertCondition::PriceAbove(10.0)),
            AlertRule::new("AAPL", AlertCondition::PriceAbove(500.0)),
            AlertRule::new("AAPL", AlertCondition::PriceAbove(20.0)),
        ]);
        let thresholds: Vec<f64> = evaluator
            .evaluate(&tick("AAPL", 100.0))
            .iter()
            .map(|event| event.condition.threshold())
            .collect();
        assert_eq!(thresholds, [30.0, 10.0, 20.0]);
    }

    #[test]
    fn priceless_ticks_do_not_become_crossing_history() {
        let mut evaluator =
            AlertEvaluator::new([AlertRule::new("AAPL", AlertCondition::CrossesAbove(150.0))]);
        evaluator.evaluate(&tick("AAPL", 149.0));
        // A heartbeat-style tick with no price must not reset the baseline.
        evaluator.evaluate(&priceless("AAPL"));
        assert_eq!(evaluator.evaluate(&tick("AAPL", 151.0)).len(), 1);
    }

    #[test]
    fn unwatched_symbols_leave_no_trace() {
        let mut evaluator =
            AlertEvaluator::new([AlertRule::new("AAPL", AlertCondition::CrossesAbove(150.0))]);
        // A shared hub carries every symbol any client subscribed to.
        assert!(evaluator.evaluate(&tick("TSLA", 400.0)).is_empty());
        assert!(!evaluator.last_price.contains_key("TSLA"));
    }

    #[test]
    fn conditions_project_onto_kind_and_threshold() {
        for condition in [
            AlertCondition::CrossesAbove(1.5),
            AlertCondition::CrossesBelow(1.5),
            AlertCondition::PriceAbove(1.5),
            AlertCondition::PriceBelow(1.5),
            AlertCondition::PercentChangeAbove(1.5),
            AlertCondition::PercentChangeBelow(1.5),
        ] {
            let round_tripped = condition.kind().with_value(condition.threshold());
            assert_eq!(round_tripped, condition);
        }

        let volume = AlertCondition::VolumeAbove(1_000.0);
        assert_eq!(volume.kind(), AlertConditionKind::VolumeAbove);
        assert_eq!(volume.kind().with_value(volume.threshold()), volume);
    }

    #[test]
    fn condition_kinds_round_trip_through_their_wire_names() {
        for kind in [
            AlertConditionKind::CrossesAbove,
            AlertConditionKind::CrossesBelow,
            AlertConditionKind::PriceAbove,
            AlertConditionKind::PriceBelow,
            AlertConditionKind::PercentChangeAbove,
            AlertConditionKind::PercentChangeBelow,
            AlertConditionKind::VolumeAbove,
        ] {
            assert_eq!(kind.as_str().parse::<AlertConditionKind>().unwrap(), kind);
        }
        assert!("wat".parse::<AlertConditionKind>().is_err());
    }

    #[tokio::test]
    async fn stream_adapter_yields_only_triggering_ticks() {
        let updates = futures::stream::iter(vec![
            Ok(tick("AAPL", 149.0)),
            Ok(tick("AAPL", 149.5)),
            Ok(tick("AAPL", 151.0)),
            Ok(tick("AAPL", 152.0)),
        ]);

        let alerts: Vec<AlertEvent> = updates
            .alerts([AlertRule::new("AAPL", AlertCondition::CrossesAbove(150.0))])
            .map(|alert| alert.unwrap())
            .collect()
            .await;

        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].update.price, Some(151.0));
        assert_eq!(alerts[0].update.symbol, "AAPL");
    }

    #[tokio::test]
    async fn stream_adapter_passes_the_terminal_error_through() {
        let updates = futures::stream::iter(vec![
            Ok(tick("AAPL", 149.0)),
            Err(FinanceError::stream(
                crate::error::StreamErrorKind::Closed,
                "gone",
            )),
        ]);

        let items: Vec<Result<AlertEvent>> = updates
            .alerts([AlertRule::new("AAPL", AlertCondition::PriceAbove(100.0))])
            .collect()
            .await;

        assert_eq!(items.len(), 2);
        assert!(items[0].is_ok());
        assert!(matches!(items[1], Err(FinanceError::Stream { .. })));
    }
}

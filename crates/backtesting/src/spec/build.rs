//! Turns a validated tree into the same strategy `StrategyBuilder` would.

use crate::condition::*;
use crate::refs::*;
use crate::strategy::{Strategy, StrategyBuilder};

use super::dynamic::{DynCondition, DynRef};
use super::node::{Arith, Compare, CondNode, Flag, Rate, RefNode, Tree, Window};

pub(crate) fn strategy(tree: &Tree) -> Box<dyn Strategy> {
    let mut builder = StrategyBuilder::new(tree.name.as_str())
        .entry(condition(&tree.entry))
        .exit(condition(&tree.exit));
    if let Some((entry, exit)) = &tree.short {
        builder = builder.with_short(condition(entry), condition(exit));
    }
    if let Some(filter) = &tree.regime_filter {
        builder = builder.regime_filter(condition(filter));
    }
    if let Some(bars) = tree.warmup {
        builder = builder.warmup(bars);
    }
    Box::new(builder.build())
}

pub(super) fn reference(node: &RefNode) -> DynRef {
    match node {
        RefNode::Const(x) => DynRef::new(constant(*x)),
        RefNode::Named { def, args, output } => (def.build)(args, *output),
        RefNode::Arith(op, left, right) => {
            let (left, right) = (reference(left), reference(right));
            match op {
                Arith::Add => DynRef::new(left.add(right)),
                Arith::Sub => DynRef::new(left.sub(right)),
                Arith::Mul => DynRef::new(left.mul(right)),
                Arith::Div => DynRef::new(left.div(right)),
            }
        }
        RefNode::Abs(inner) => DynRef::new(reference(inner).abs()),
        RefNode::Window(kind, of, bars) => {
            let of = reference(of);
            match kind {
                Window::Lag => DynRef::new(of.lag(*bars)),
                Window::Highest => DynRef::new(of.highest(*bars)),
                Window::Lowest => DynRef::new(of.lowest(*bars)),
            }
        }
    }
}

fn condition(node: &CondNode) -> DynCondition {
    match node {
        CondNode::Compare(op, left, RefNode::Const(threshold)) => {
            threshold_compare(*op, reference(left), *threshold)
        }
        CondNode::Compare(op, left, right) => ref_compare(*op, reference(left), reference(right)),
        CondNode::Between { of, low, high } => {
            DynCondition::new(reference(of).between(*low, *high))
        }
        CondNode::Equals {
            of,
            value,
            tolerance,
        } => DynCondition::new(reference(of).equals(*value, *tolerance)),
        CondNode::All(items) => DynCondition::new(junction(items).all()),
        CondNode::Any(items) => DynCondition::new(junction(items).any()),
        CondNode::Not(inner) => DynCondition::new(condition(inner).not()),
        CondNode::Rate(kind, rate) => rate_condition(*kind, *rate),
        CondNode::HeldForBars(bars) => DynCondition::new(held_for_bars(*bars)),
        CondNode::Flag(flag) => flag_condition(*flag),
        CondNode::Htf {
            interval,
            region,
            condition: inner,
        } => match region {
            Some(region) => DynCondition::new(htf_region(*interval, *region, condition(inner))),
            None => DynCondition::new(htf(*interval, condition(inner))),
        },
    }
}

fn junction(items: &[CondNode]) -> ConditionBuilder<DynCondition> {
    items.iter().fold(ConditionBuilder::new(), |builder, item| {
        builder.with_condition(condition(item))
    })
}

fn threshold_compare(op: Compare, left: DynRef, threshold: f64) -> DynCondition {
    match op {
        Compare::Above => DynCondition::new(left.above(threshold)),
        Compare::Below => DynCondition::new(left.below(threshold)),
        Compare::CrossesAbove => DynCondition::new(left.crosses_above(threshold)),
        Compare::CrossesBelow => DynCondition::new(left.crosses_below(threshold)),
    }
}

fn ref_compare(op: Compare, left: DynRef, right: DynRef) -> DynCondition {
    match op {
        Compare::Above => DynCondition::new(left.above_ref(right)),
        Compare::Below => DynCondition::new(left.below_ref(right)),
        Compare::CrossesAbove => DynCondition::new(left.crosses_above_ref(right)),
        Compare::CrossesBelow => DynCondition::new(left.crosses_below_ref(right)),
    }
}

fn rate_condition(kind: Rate, rate: f64) -> DynCondition {
    match kind {
        Rate::StopLoss => DynCondition::new(stop_loss(rate)),
        Rate::TakeProfit => DynCondition::new(take_profit(rate)),
        Rate::TrailingStop => DynCondition::new(trailing_stop(rate)),
        Rate::TrailingTakeProfit => DynCondition::new(trailing_take_profit(rate)),
    }
}

fn flag_condition(flag: Flag) -> DynCondition {
    match flag {
        Flag::HasPosition => DynCondition::new(has_position()),
        Flag::NoPosition => DynCondition::new(no_position()),
        Flag::IsLong => DynCondition::new(is_long()),
        Flag::IsShort => DynCondition::new(is_short()),
        Flag::InProfit => DynCondition::new(in_profit()),
        Flag::InLoss => DynCondition::new(in_loss()),
    }
}

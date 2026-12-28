//! A Map Range node: a number taken from one range to another, From min and From max going to
//! To min and To max, in proportion, by steps or easing ([`MapRangeMode`]). The graph alone
//! decides it: evaluation and what an editor shows of an input it drives read it alike
//! ([`apply`]). Muted, it gives its Value.
//!
//! A From range of no width takes every number to To min; a result that is no finite number
//! gives 0.

use super::*;
use crate::value::MapRangeMode;

kind!(MapRange);
/// How it goes from one range to the other.
pub const MODE: In<MapRange, MapRangeMode> = In::new(0);
/// The number it takes.
pub const VALUE: In<MapRange, f64> = In::new(1);
/// Where the range it takes the number from starts.
pub const FROM_MIN: In<MapRange, f64> = In::new(2);
/// Where that range ends.
pub const FROM_MAX: In<MapRange, f64> = In::new(3);
/// Where the range it gives starts.
pub const TO_MIN: In<MapRange, f64> = In::new(4);
/// Where that range ends.
pub const TO_MAX: In<MapRange, f64> = In::new(5);
/// How many equal steps the range climbs, stepped, a whole number: 1 at least.
pub const STEPS: In<MapRange, i64> = In::new(6);
/// Whether a number past the From range gives the end of the To range, in proportion or by
/// steps; easing always does.
pub const CLAMP: In<MapRange, bool> = In::new(7);
/// The number in the To range.
pub const RESULT: Out<MapRange, f64> = Out::new(0);
/// Its definition.
pub const KIND: &NodeKind = &NodeKind {
    id: "koebi.math.map_range",
    name: "Map Range",
    family: Family::Math,
    inputs: &[
        MODE.decl("Mode")
            .initial(Initial::Enum(EnumKind::MapRangeMode, 0)),
        VALUE.decl("Value").initial(Initial::Float(1.0)),
        FROM_MIN.decl("From min").initial(Initial::Float(0.0)),
        FROM_MAX.decl("From max").initial(Initial::Float(1.0)),
        TO_MIN.decl("To min").initial(Initial::Float(0.0)),
        TO_MAX.decl("To max").initial(Initial::Float(1.0)),
        STEPS.decl("Steps").initial(Initial::Int(4)),
        CLAMP.decl("Clamp").initial(Initial::Bool(true)),
    ],
    outputs: &[RESULT.decl("Result")],
};

/// What output `output` gives, `read` giving the value each input takes: the mode read first,
/// then only what it uses, each 0 (or off) when it gives none. `None` for an output it does
/// not have.
pub(crate) fn computed(
    output: usize,
    mut read: impl FnMut(usize) -> Option<Value>,
) -> Option<Value> {
    if output != RESULT.index() {
        return None;
    }
    let mode = (read(MODE.index()).as_ref())
        .and_then(MapRangeMode::from_value)
        .unwrap_or_default();
    let mut number = |input: In<MapRange, f64>| {
        (read(input.index()).as_ref())
            .and_then(f64::from_value)
            .unwrap_or(0.0)
    };
    let value = number(VALUE);
    let from = (number(FROM_MIN), number(FROM_MAX));
    let to = (number(TO_MIN), number(TO_MAX));
    let steps = if mode.reads_steps() {
        (read(STEPS.index()).as_ref())
            .and_then(i64::from_value)
            .unwrap_or(1)
    } else {
        1
    };
    let clamp = mode.reads_clamp()
        && (read(CLAMP.index()).as_ref())
            .and_then(bool::from_value)
            .unwrap_or(false);
    Some(Value::Float(apply(mode, value, (from, to), steps, clamp)))
}

/// `value` taken from range `from` to range `to` by `mode`, `steps` equal steps when stepped
/// (1 at least): To min and each step after it, To max only from From max on. Kept within
/// `to` when `clamp` (easing always is); a From range of no width gives To min, and a result
/// that is no finite number 0.
#[must_use]
pub fn apply(
    mode: MapRangeMode,
    value: f64,
    ((from_min, from_max), (to_min, to_max)): ((f64, f64), (f64, f64)),
    steps: i64,
    clamp: bool,
) -> f64 {
    let width = from_max - from_min;
    let share = if width == 0.0 {
        0.0
    } else {
        (value - from_min) / width
    };
    let share = match mode {
        MapRangeMode::Linear => share,
        MapRangeMode::Stepped => {
            let steps = f64::from(u32::try_from(steps.max(1)).unwrap_or(u32::MAX));
            (share * steps).floor() / steps
        }
        MapRangeMode::SmoothStep => {
            let t = share.clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        }
        MapRangeMode::SmootherStep => {
            let t = share.clamp(0.0, 1.0);
            t * t * t * (t * (6.0 * t - 15.0) + 10.0)
        }
    };
    let share = if clamp { share.clamp(0.0, 1.0) } else { share };
    mix::numbers(share, to_min, to_max)
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNIT: ((f64, f64), (f64, f64)) = ((0.0, 1.0), (0.0, 10.0));

    #[test]
    fn linear_goes_in_proportion_clamped_or_not() {
        let linear = |value, clamp| apply(MapRangeMode::Linear, value, UNIT, 1, clamp);
        assert_eq!(linear(0.25, false), 2.5);
        assert_eq!(linear(1.5, false), 15.0);
        assert_eq!(linear(1.5, true), 10.0);
        assert_eq!(linear(-1.0, true), 0.0);
        // Reversed ranges map backwards.
        let reversed = ((1.0, 0.0), (10.0, 20.0));
        assert_eq!(apply(MapRangeMode::Linear, 0.25, reversed, 1, false), 17.5);
    }

    #[test]
    fn stepped_climbs_by_whole_steps_and_reaches_the_end() {
        let stepped = |value, steps| apply(MapRangeMode::Stepped, value, UNIT, steps, true);
        assert_eq!(stepped(0.24, 4), 0.0);
        assert_eq!(stepped(0.26, 4), 2.5);
        assert_eq!(stepped(0.99, 4), 7.5);
        assert_eq!(stepped(1.0, 4), 10.0);
        // Fewer than one step counts as one; the most, as many as a u32 holds.
        assert_eq!(stepped(0.5, 0), 0.0);
        assert_eq!(stepped(0.5, i64::MIN), 0.0);
        assert!((stepped(0.5, i64::MAX) - 5.0).abs() < 1e-6);
        // Exactly To max at From max, however far To min is.
        let far = ((0.0, 1.0), (1e16, 1.0));
        assert_eq!(apply(MapRangeMode::Stepped, 1.0, far, 3, true), 1.0);
    }

    #[test]
    fn easing_stays_within_the_range_and_meets_linear_at_its_middle() {
        for mode in [MapRangeMode::SmoothStep, MapRangeMode::SmootherStep] {
            let eased = |value| apply(mode, value, UNIT, 1, false);
            assert_eq!(eased(-2.0), 0.0);
            assert_eq!(eased(3.0), 10.0);
            assert!((eased(0.5) - 5.0).abs() < 1e-12);
            // Slower than linear near the start.
            assert!(eased(0.1) < 1.0);
        }
        let smoother = apply(MapRangeMode::SmootherStep, 0.1, UNIT, 1, false);
        let smooth = apply(MapRangeMode::SmoothStep, 0.1, UNIT, 1, false);
        assert!(smoother < smooth);
    }

    #[test]
    fn an_empty_range_gives_to_min_and_no_number_gives_0() {
        let empty = ((2.0, 2.0), (5.0, 9.0));
        assert_eq!(apply(MapRangeMode::Linear, 7.0, empty, 1, false), 5.0);
        let huge = ((0.0, f64::MIN_POSITIVE), (0.0, f64::MAX));
        assert_eq!(apply(MapRangeMode::Linear, 1.0, huge, 1, false), 0.0);
    }

    #[test]
    fn only_what_the_mode_uses_is_read() {
        let mut asked = Vec::new();
        let read = |index: usize| {
            asked.push(index);
            KIND.inputs.get(index).map(|input| input.initial.value())
        };
        assert_eq!(computed(RESULT.index(), read), Some(Value::Float(1.0)));
        assert!(!asked.contains(&STEPS.index()));
        assert_eq!(computed(1, |_| None), None);
    }
}

//! What a modal transform reads, for the selection's and the marks' alike: the pointer it
//! follows, wrapped in the canvas and slowed under Shift; a turn and a scale about the pivot;
//! the values typed, read as Blender's numeric input; the session's increments.

use koebi_core::expr::{self, Unit};
use koebi_core::{Rect, Vec2};
use koebi_doc::Session;
use koebi_doc::session::{SnapAffect, SnapTargets};
use koebi_geom::Vector;
use koebi_ui::{Ui, VirtualCursor};

use super::Kind;
use crate::editors::lengths::Lengths;
use crate::snap;
use crate::transform::Change;

/// Values typed during a transform, as Blender's numeric input: x then y (a turn has one); and
/// the label that shows them, kept to be drawn without allocating.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Typed {
    texts: [String; 2],
    field: usize,
    /// What shows them, as [`Typed::describe`] wrote it last.
    shown: String,
}

impl Typed {
    /// Whether anything was typed.
    pub(super) fn is_active(&self) -> bool {
        self.texts.iter().any(|text| !text.is_empty())
    }

    /// Takes `text` typed: digits, signs, operators, parentheses and decimal marks, and once
    /// a value is started, the letters of units, but x and y, which stay the axes' keys.
    pub(super) fn take(&mut self, text: &str) {
        for character in text.chars() {
            let current = &mut self.texts[self.field];
            let numeric = character.is_ascii_digit() || "+-*/^().,".contains(character);
            let unit = character.is_alphabetic()
                && !matches!(character, 'x' | 'X' | 'y' | 'Y')
                && !current.is_empty();
            if numeric || unit || (character == '°' && !current.is_empty()) {
                current.push(character);
            }
        }
    }

    /// Takes the last character of the value being typed back.
    pub(super) fn backspace(&mut self) {
        self.texts[self.field].pop();
    }

    /// Goes to the next of `fields` values.
    pub(super) fn next(&mut self, fields: usize) {
        self.field = (self.field + 1) % fields.max(1);
    }

    /// Each value typed, in `unit` (plain numbers without one); `None` where nothing was typed
    /// or it does not read.
    pub(super) fn values(&self, unit: Option<&Unit>) -> [Option<f64>; 2] {
        let context = expr::Context {
            unit,
            ..expr::Context::default()
        };
        self.texts
            .each_ref()
            .map(|text| expr::evaluate(text, &context).ok())
    }

    /// Each length typed, in document units: plain numbers count in `lengths`' unit, the
    /// document's, numbers with another unit are converted; `None` where nothing was typed or
    /// it does not read.
    pub(super) fn lengths(&self, lengths: Lengths) -> [Option<f64>; 2] {
        self.values(Some(lengths.unit))
            .map(|value| value.map(|value| lengths.stored(value)))
    }

    /// The text of value `index`, and whether it is the one being typed.
    fn text(&self, index: usize) -> (&str, bool) {
        (&self.texts[index], self.field == index)
    }

    /// Writes what shows the values: `title`, then each after its name in `names`, the one
    /// being typed marked: `Move   x: 12mm|   y: 0`. In place: once long enough, it allocates
    /// nothing.
    pub(super) fn describe(&mut self, title: &str, names: &[&str]) {
        let mut shown = core::mem::take(&mut self.shown);
        shown.clear();
        shown.push_str(title);
        for (index, name) in names.iter().enumerate() {
            let (typed, current) = self.text(index);
            shown.push_str("   ");
            shown.push_str(name);
            shown.push_str(": ");
            shown.push_str(typed);
            if current {
                shown.push('|');
            }
        }
        self.shown = shown;
    }

    /// What shows the values, as [`Typed::describe`] wrote it last.
    pub(super) fn shown(&self) -> &str {
        &self.shown
    }
}

/// The pointer a transform follows: where it began, the cursor drawn, wrapped in the canvas, and
/// the motion that counts since, slowed under Shift.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Follow {
    /// Where the pointer was when it began (local units).
    start: Vec2,
    /// The cursor drawn, wrapped in the canvas.
    cursor: VirtualCursor,
    /// The motion that counts since it began.
    effective: Vec2,
    /// Whether a frame ran it already: the motion of the frame it starts in came before it.
    running: bool,
    /// Whether Shift is held since it began, as the key that began it may ask (Shift+D): it
    /// means nothing more until it is pressed again.
    held: bool,
    /// Whether Shift is held for precision.
    precise: bool,
}

impl Follow {
    /// The pointer followed from `at`.
    pub(super) fn new(at: Vec2) -> Self {
        Self {
            start: at,
            cursor: VirtualCursor::new(at),
            effective: Vec2::ZERO,
            running: false,
            held: true,
            precise: false,
        }
    }

    /// Follows this frame's motion of the pointer, wrapped in the canvas `area`, a tenth of it
    /// under Shift ([`Self::precise`]); holds the pointer.
    pub(super) fn follow(&mut self, ui: &mut Ui<'_>, area: Rect) {
        let motion = ui.wrap_pointer(&mut self.cursor, area);
        let shift = ui.input().modifiers().shift();
        self.held &= shift;
        self.precise = shift && !self.held;
        if self.running {
            let slow = if self.precise { 0.1 } else { 1.0 };
            self.effective += motion * slow;
        } else {
            // The pointer was where the transform starts: what it did before does not count.
            self.cursor = VirtualCursor::new(self.start);
            self.running = true;
        }
        ui.hold_pointer();
    }

    /// Where the pointer began.
    pub(super) const fn start(&self) -> Vec2 {
        self.start
    }

    /// Where the motion that counts brings it.
    pub(super) fn now(&self) -> Vec2 {
        self.start + self.effective
    }

    /// Whether no motion counts yet: the pointer is where it began.
    pub(super) fn still(&self) -> bool {
        self.effective == Vec2::ZERO
    }

    /// The cursor drawn.
    pub(super) const fn cursor(&self) -> VirtualCursor {
        self.cursor
    }

    /// Whether Shift asks for precision this frame.
    pub(super) const fn precise(&self) -> bool {
        self.precise
    }

    /// Whether a frame followed it already.
    pub(super) const fn running(&self) -> bool {
        self.running
    }
}

/// A turn with the pointer about a pivot, unwrapped: past a half turn, it keeps going.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Turn {
    /// The turn so far.
    angle: f64,
    /// The last direction from the pivot, from where it began.
    last: f64,
}

impl Turn {
    /// The turn so far, the pointer at `now` having begun at `start` about `pivot` (points of
    /// the area), in radians from x toward y.
    pub(super) fn about(&mut self, pivot: Vec2, start: Vec2, now: Vec2) -> f64 {
        let direction = |point: Vec2| {
            let line = point - pivot;
            f64::from(line.y).atan2(f64::from(line.x))
        };
        let current = direction(now) - direction(start);
        let mut step = current - self.last;
        step -= core::f64::consts::TAU * (step / core::f64::consts::TAU).round();
        self.angle += step;
        self.last = current;
        self.angle
    }
}

/// The scale factors of the pointer at `now` having begun at `start`, by its distance to
/// `pivot` (points of the area): along x alone, y alone or both as `axis` says.
pub(super) fn scaled(pivot: Vec2, start: Vec2, now: Vec2, axis: Option<usize>) -> Vector {
    let from = (start - pivot).length();
    let factor = if from > f32::EPSILON {
        f64::from((now - pivot).length() / from)
    } else {
        1.0
    };
    match axis {
        Some(0) => Vector::new(factor, 1.0),
        Some(_) => Vector::new(1.0, factor),
        None => Vector::new(factor, factor),
    }
}

/// A turn or a scale rounded to the session's increments as its snapping says, when the magnet
/// is on (Ctrl inverting it, `invert`), finer when `precise`; other changes as they are.
pub(super) fn snapped_increments(
    session: &Session,
    change: Change,
    invert: bool,
    precise: bool,
) -> Change {
    let settings = session.context().snapping;
    if settings.enabled == invert || !settings.targets.contains(SnapTargets::INCREMENT) {
        return change;
    }
    match change {
        Change::Rotate(angle) if settings.affect.contains(SnapAffect::ROTATE) => {
            let step = if precise {
                settings.rotate_precision
            } else {
                settings.rotate_increment
            };
            Change::Rotate(snap::increment(angle.to_degrees(), step).to_radians())
        }
        Change::Scale(factors) if settings.affect.contains(SnapAffect::SCALE) => {
            let step = if precise { 0.01 } else { 0.1 };
            Change::Scale(Vector::new(
                snap::increment(factors.x, step),
                snap::increment(factors.y, step),
            ))
        }
        other => other,
    }
}

/// The change typed `values` ask for in a transform of `kind` constrained to `axis`, along
/// `axes` (the orientation's, in the world); `None` while nothing typed reads.
pub(super) fn typed_change(
    kind: Kind,
    axis: Option<usize>,
    values: [Option<f64>; 2],
    axes: [Vector; 2],
) -> Option<Change> {
    if values.iter().all(Option::is_none) {
        return None;
    }
    let [first, second] = values;
    Some(match kind {
        Kind::Move => match axis {
            Some(index) => Change::Move(axes[index] * first.unwrap_or(0.0)),
            None => Change::Move(axes[0] * first.unwrap_or(0.0) + axes[1] * second.unwrap_or(0.0)),
        },
        Kind::Rotate => Change::Rotate(first.unwrap_or(0.0).to_radians()),
        Kind::Scale => {
            let factor = first.unwrap_or(1.0);
            match (axis, second) {
                (Some(0), _) => Change::Scale(Vector::new(factor, 1.0)),
                (Some(_), _) => Change::Scale(Vector::new(1.0, factor)),
                (None, Some(y)) => Change::Scale(Vector::new(factor, y)),
                (None, None) => Change::Scale(Vector::new(factor, factor)),
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use koebi_core::expr::MILLIMETER;

    use super::*;

    #[test]
    fn typing_keeps_numbers_operators_and_units_but_the_axes_keys() {
        let mut typed = Typed::default();
        assert!(!typed.is_active());
        // A letter before a number is not a unit; x and y stay the axes' keys.
        typed.take("mx12.5+yx2,5 mm");
        assert_eq!(typed.text(0), ("12.5+2,5mm", true));
        typed.backspace();
        typed.backspace();
        typed.next(2);
        typed.take("-3cm");
        assert_eq!(typed.text(1), ("-3cm", true));
        let [x, y] = typed.values(Some(&MILLIMETER));
        assert!((x.unwrap() - 15.0).abs() < 1e-9);
        assert!((y.unwrap() + 30.0).abs() < 1e-9);
        // What does not read yet gives nothing.
        typed.take("+");
        assert_eq!(typed.values(Some(&MILLIMETER))[1], None);
        typed.next(2);
        assert!(typed.text(0).1);
    }

    #[test]
    fn lengths_typed_count_in_the_document_s_unit_and_come_back_in_millimetres() {
        let mut typed = Typed::default();
        typed.take("1");
        typed.next(2);
        typed.take("10mm");
        let inches = Lengths::system(koebi_doc::UnitSystem::Imperial);
        assert_eq!(typed.lengths(inches), [Some(25.4), Some(10.0)]);
        let pixels = Lengths::system(koebi_doc::UnitSystem::Pixel);
        typed.take("1");
        assert_eq!(typed.lengths(pixels)[1], None);
        let mut typed = Typed::default();
        typed.take("96");
        assert_eq!(typed.lengths(pixels)[0], Some(25.4));
    }

    #[test]
    fn what_shows_the_values_is_written_in_place() {
        let mut typed = Typed::default();
        typed.take("12mm");
        typed.describe("Move", &["x", "y"]);
        assert_eq!(typed.shown(), "Move   x: 12mm|   y: ");
        typed.next(2);
        typed.take("3");
        typed.describe("Move", &["x", "y"]);
        assert_eq!(typed.shown(), "Move   x: 12mm   y: 3|");
        // Written again as long, it keeps its storage.
        let storage = typed.shown().as_ptr();
        typed.describe("Move", &["x", "y"]);
        assert_eq!(typed.shown().as_ptr(), storage);
    }

    #[test]
    fn typed_values_become_moves_turns_and_scales_along_the_axes() {
        let axes = [Vector::new(1.0, 0.0), Vector::new(0.0, 1.0)];
        assert_eq!(typed_change(Kind::Move, None, [None, None], axes), None);
        assert_eq!(
            typed_change(Kind::Move, None, [Some(12.0), Some(5.0)], axes),
            Some(Change::Move(Vector::new(12.0, 5.0)))
        );
        // Constrained, the first value goes along the axis.
        assert_eq!(
            typed_change(Kind::Move, Some(1), [Some(7.0), None], axes),
            Some(Change::Move(Vector::new(0.0, 7.0)))
        );
        assert_eq!(
            typed_change(Kind::Rotate, None, [Some(90.0), None], axes),
            Some(Change::Rotate(core::f64::consts::FRAC_PI_2))
        );
        // One factor scales evenly; two, each axis; constrained, one axis.
        assert_eq!(
            typed_change(Kind::Scale, None, [Some(2.0), None], axes),
            Some(Change::Scale(Vector::new(2.0, 2.0)))
        );
        assert_eq!(
            typed_change(Kind::Scale, None, [Some(2.0), Some(3.0)], axes),
            Some(Change::Scale(Vector::new(2.0, 3.0)))
        );
        assert_eq!(
            typed_change(Kind::Scale, Some(0), [Some(2.0), None], axes),
            Some(Change::Scale(Vector::new(2.0, 1.0)))
        );
        // Along turned axes, a move goes their way.
        let turned = [Vector::new(0.0, 1.0), Vector::new(-1.0, 0.0)];
        assert_eq!(
            typed_change(Kind::Move, None, [Some(4.0), None], turned),
            Some(Change::Move(Vector::new(0.0, 4.0)))
        );
    }
}

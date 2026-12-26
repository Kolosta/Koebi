//! G, R and S over a Viewport's canvas in Line Mark mode (#310): modal Slide, Rotate and Scale
//! of the selected marks the viewport shows, as the selection's transforms go ([`super`]).
//!
//! - **G** slides the marks along their lines ([`Slide`]): the selected mark nearest the
//!   pointer follows it, the others go as far. A distance typed, in millimeters, slides them
//!   that far, back when negative. Until the pointer moves, they stay exactly where they were.
//! - **R** turns each mark's objects about their own point, by the pointer's turn about the
//!   middle of the marks; degrees typed. Each turns the way the pointer does, whichever side of
//!   its line it lies on: an object on the left shows mirrored, its rotation turning the other
//!   way ([`koebi_doc::marks::mirrored`]).
//! - **S** scales each mark's objects along their line (their length) and across it (their
//!   width), by the pointer's distance to that middle; **X** keeps to the length, **Y** to the
//!   width; factors typed, Tab going from one to the other.
//! - As the selection's transforms: Shift slows the pointer to a tenth; the left button or
//!   Enter confirm, as one undo step; Escape or the right button put everything back; with the
//!   magnet, turns and scales round to the session's increments. The objects at a gap's ends
//!   turn and scale with it.

use koebi_core::expr::DEGREE;
use koebi_core::input::Key;
use koebi_core::{Rect, Vec2};
use koebi_doc::marks::{MarkObject, StrokeMark};
use koebi_doc::ops;
use koebi_doc::session::{MarkRef, Owner};
use koebi_doc::{Document, Mode, Selection, Session};
use koebi_geom::{Point, Vector};
use koebi_i18n::{n_, tr};
use koebi_input::{ActionDef, ActionKind, Hint, Shortcut};
use koebi_ui::{CursorGlyph, OperationEnd, PointerButton, Ui};

use super::guides::{cross, dashed, draw_typed};
use super::input::{Turn, Typed, scaled, snapped_increments, typed_change};
use super::{AXIS_X, AXIS_Y, End, Kind, Maps, ModalStyle, TRANSFORM};
use crate::editors::lengths::Lengths;
use crate::editors::pointer::Follow;
use crate::editors::viewport::LINE_MARK_MODE;
use crate::line_marks::{LineMarkStyle, Lines, Slide};
use crate::transform::Change;

/// Slides the selected marks along their lines with the pointer.
pub(crate) static SLIDE: ActionDef = ActionDef {
    id: "line-mark.slide",
    label: n_!("Slide Marks"),
    description: n_!(
        "Slides the selected marks along their lines with the pointer, until a click confirms."
    ),
    context: LINE_MARK_MODE,
    defaults: &[Shortcut::key(Key::G)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 3)),
};

/// Turns the objects of the selected marks with the pointer.
pub(crate) static ROTATE: ActionDef = ActionDef {
    id: "line-mark.rotate",
    label: n_!("Rotate Marks"),
    description: n_!(
        "Turns the objects of the selected marks about their points with the pointer, until a \
        click confirms."
    ),
    context: LINE_MARK_MODE,
    defaults: &[Shortcut::key(Key::R)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 4)),
};

/// Scales the objects of the selected marks with the pointer.
pub(crate) static SCALE: ActionDef = ActionDef {
    id: "line-mark.scale",
    label: n_!("Scale Marks"),
    description: n_!(
        "Scales the objects of the selected marks with the pointer, along their line and across \
        it, until a click confirms."
    ),
    context: LINE_MARK_MODE,
    defaults: &[Shortcut::key(Key::S)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 5)),
};

/// Which transform each action starts.
pub(crate) const KINDS: [(&ActionDef, Kind); 3] = [
    (&SLIDE, Kind::Move),
    (&ROTATE, Kind::Rotate),
    (&SCALE, Kind::Scale),
];

/// The action that starts `kind`.
const fn action(kind: Kind) -> &'static ActionDef {
    match kind {
        Kind::Move => &SLIDE,
        Kind::Rotate => &ROTATE,
        Kind::Scale => &SCALE,
    }
}

/// A modal transform of the selected marks in progress, in one viewport.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MarkModal {
    /// G, R or S.
    kind: Kind,
    /// The viewport whose gesture it is.
    owner: Owner,
    /// The pointer it follows.
    pointer: Follow,
    /// The values typed, which replace the pointer's.
    typed: Typed,
    /// The middle of the selected marks' handles, in the world: what R and S measure about.
    pivot: Point,
    /// What it moves.
    held: Held,
}

/// What a transform of marks moves.
#[derive(Clone, Debug, PartialEq)]
enum Held {
    /// G: the marks sliding, and the distance they were put to last, typed or none: what a
    /// frame asking for it again does not do again.
    Slide { slide: Slide, put: Option<f64> },
    /// R and S: the marks whose objects turn or scale.
    Objects(Objects),
}

/// The marks whose objects R or S turn or scale.
#[derive(Clone, Debug, PartialEq)]
struct Objects {
    /// The marks, sorted, each once.
    marks: Vec<MarkRef>,
    /// Each as it was when the transform began, in the same order.
    before: Vec<Before>,
    /// What a scale keeps to: 0 the length, 1 the width.
    axis: Option<usize>,
    /// The turn so far.
    turn: Turn,
    /// The change applied last: what a frame asking for it again does not apply again.
    applied: Option<Change>,
}

/// A mark as it was when R or S began.
#[derive(Clone, Debug, PartialEq)]
struct Before {
    mark: StrokeMark,
    /// Whether each of its objects shows mirrored, depth first: they turn the other way.
    mirrored: Vec<bool>,
}

impl MarkModal {
    /// Starts `kind` on the selected marks `lines` show, with the pointer at `at` (a point of
    /// the area), as `owner`'s gesture; `None` outside Line Mark mode, when no selected mark
    /// shows, or while another editor's gesture is in progress. `to_screen` maps the world into
    /// the area.
    pub(crate) fn begin(
        kind: Kind,
        session: &mut Session,
        owner: Owner,
        at: Vec2,
        lines: &Lines,
        to_screen: &dyn Fn(Point) -> Vec2,
    ) -> Option<Self> {
        if session.mode() != Mode::LineMark {
            return None;
        }
        let selection = session.selection();
        let (grabbed, pivot) = lines.selected_near(selection, to_screen, at)?;
        let held = if kind == Kind::Move {
            Held::Slide {
                slide: Slide::new(lines, selection, grabbed)?,
                put: None,
            }
        } else {
            Held::Objects(Objects::new(lines, session.document(), selection)?)
        };
        session.begin(owner, action(kind).label).ok()?;
        Some(Self {
            kind,
            owner,
            pointer: Follow::new(at),
            typed: Typed::default(),
            pivot,
            held,
        })
    }

    /// Keeps the transform going this frame in the canvas `area`, which `maps` map to the
    /// document; how it ended, once it did.
    pub(crate) fn update(
        &mut self,
        ui: &mut Ui<'_>,
        session: &mut Session,
        area: Rect,
        maps: Maps<'_>,
    ) -> Option<End> {
        let mut end = ui.operation();
        if end.is_none() && ui.button_press_position(PointerButton::Primary).is_some() {
            end = Some(OperationEnd::Confirmed);
        }
        match end {
            Some(OperationEnd::Cancelled) => {
                session.cancel(self.owner);
                return Some(End::Cancelled);
            }
            Some(OperationEnd::Confirmed) => {
                session.commit(self.owner);
                return Some(End::Kept);
            }
            None => {}
        }
        // The gesture ended elsewhere: nothing holds the marks any longer.
        if session.gesture(self.owner).is_none() {
            return Some(End::Cancelled);
        }
        // Going on: its keys apply wherever the pointer is, until the next frame, and what is
        // typed comes as text.
        ui.grab(TRANSFORM);
        ui.text_input(area);
        if let Held::Objects(objects) = &mut self.held
            && self.kind == Kind::Scale
        {
            // Only a scale has two ways to keep to: along the line and across it.
            for (action, index) in [(&AXIS_X, 0), (&AXIS_Y, 1)] {
                if ui.triggered(action) {
                    objects.axis = (objects.axis != Some(index)).then_some(index);
                }
            }
        }
        self.typed.take(ui.input().text());
        for key in ui.input().keys_pressed() {
            match key {
                Key::Backspace => self.typed.backspace(),
                Key::Tab if self.kind == Kind::Scale => self.typed.next(2),
                _ => {}
            }
        }
        self.pointer.follow(ui, area);
        let names: &[&str] = match self.kind {
            Kind::Move => &["d"],
            Kind::Rotate => &["\u{b0}"],
            Kind::Scale => &["x", "y"],
        };
        self.typed.describe(tr(action(self.kind).label), names);
        let invert = ui.input().modifiers().ctrl();
        let Self {
            kind,
            owner,
            pointer,
            typed,
            pivot,
            held,
        } = self;
        let failed = match held {
            Held::Slide { slide, put } => {
                let lengths = Lengths::of_document(session.document());
                if !moved(slide, put, (pointer, typed, lengths), maps.to_document) {
                    return None;
                }
                let document = session.gesture(*owner)?;
                slide.write(document).err()
            }
            Held::Objects(objects) => {
                let change = if typed.is_active() {
                    objects.typed(*kind, typed)
                } else {
                    let pointed = objects.pointed(*kind, pointer, (maps.to_screen)(*pivot));
                    snapped_increments(session, pointed, invert, pointer.is_precise())
                };
                let document = session.gesture(*owner)?;
                objects.apply(document, change).err()
            }
        };
        if let Some(error) = failed {
            koebi_core::warn!("the marks could not change: {error:?}");
        }
        None
    }

    /// Draws the transform's guides in `style` and its pointer over the canvas `area` of its
    /// viewport: where sliding marks began, drawn in `marks`, or the middle the turn or the
    /// scale is measured about. `to_screen` maps the world into the area.
    pub(crate) fn draw(
        &self,
        ui: &mut Ui<'_>,
        area: Rect,
        style: ModalStyle,
        marks: &LineMarkStyle,
        to_screen: &dyn Fn(Point) -> Vec2,
    ) {
        let pivot = to_screen(self.pivot);
        let glyph = match &self.held {
            Held::Slide { slide, .. } => {
                slide.draw(ui.scene(), to_screen, marks);
                CursorGlyph::Move
            }
            Held::Objects(_) => {
                let scene = ui.scene();
                cross(scene, pivot, style);
                dashed(scene, pivot, self.pointer.cursor().folded(area), style);
                if self.kind == Kind::Rotate {
                    CursorGlyph::Rotate { pivot }
                } else {
                    CursorGlyph::Scale { pivot }
                }
            }
        };
        ui.cursor_glyph(glyph, self.pointer.cursor(), area);
        if self.typed.is_active() {
            draw_typed(ui, area, &self.typed);
        }
    }
}

/// Slides the marks to the distance `typed`, or with `pointer`, `to_document` mapping the area
/// into the world; whether they moved. While the pointer stays where it began they lie exactly
/// where they were: measuring them again would move them by its error. A distance put once is
/// not put again, as `put` remembers.
fn moved(
    slide: &mut Slide,
    put: &mut Option<f64>,
    (pointer, typed, lengths): (&Follow, &Typed, Lengths),
    to_document: &dyn Fn(Vec2) -> Point,
) -> bool {
    if typed.is_active() || pointer.is_still() {
        // Typed and not read yet, they stay.
        let distance = if typed.is_active() {
            typed.lengths(lengths)[0]
        } else {
            Some(0.0)
        };
        return match distance {
            Some(distance) if *put != Some(distance) => {
                slide.go_to(distance);
                *put = Some(distance);
                true
            }
            _ => false,
        };
    }
    *put = None;
    let motion = to_document(pointer.now()) - to_document(pointer.start());
    slide
        .origin()
        .is_some_and(|origin| slide.to(origin + motion))
}

impl Objects {
    /// The selected marks `lines` show, as `document` holds them; `None` when none shows.
    fn new(lines: &Lines, document: &Document, selection: &Selection) -> Option<Self> {
        let mut shown: Vec<MarkRef> = lines.selected(selection).collect();
        shown.sort_unstable();
        shown.dedup();
        let mut marks = Vec::with_capacity(shown.len());
        let mut before = Vec::with_capacity(shown.len());
        for mark in shown {
            let Some(was) = ops::stroke_settings(document, mark.stroke)
                .and_then(|settings| settings.marks.get(usize::try_from(mark.index).ok()?))
            else {
                continue;
            };
            let mut mirrored = Vec::new();
            lines.mirrored(mark, was, &mut mirrored);
            marks.push(mark);
            before.push(Before {
                mark: was.clone(),
                mirrored,
            });
        }
        (!marks.is_empty()).then_some(Self {
            marks,
            before,
            axis: None,
            turn: Turn::default(),
            applied: None,
        })
    }

    /// The change of `kind` the values `typed` ask for; the last one while they do not read.
    fn typed(&self, kind: Kind, typed: &Typed) -> Change {
        let unit = (kind == Kind::Rotate).then_some(&DEGREE);
        let axes = [Vector::new(1.0, 0.0), Vector::new(0.0, 1.0)];
        typed_change(kind, self.axis, typed.values(unit), axes).unwrap_or(self.last(kind))
    }

    /// The change of `kind` the pointer asks for, about `pivot` (a point of the area).
    fn pointed(&mut self, kind: Kind, pointer: &Follow, pivot: Vec2) -> Change {
        let (start, now) = (pointer.start(), pointer.now());
        if kind == Kind::Rotate {
            Change::Rotate(self.turn.about(pivot, start, now))
        } else {
            Change::Scale(scaled(pivot, start, now, self.axis))
        }
    }

    /// The change applied last; before any, the turn or the scale that changes nothing.
    fn last(&self, kind: Kind) -> Change {
        match self.applied {
            Some(change) => change,
            None if kind == Kind::Rotate => Change::Rotate(0.0),
            None => Change::Scale(Vector::new(1.0, 1.0)),
        }
    }

    /// Turns or scales the marks' objects in `document` by `change`, from what they were,
    /// unless it was applied last; how many marks changed.
    ///
    /// # Errors
    ///
    /// When the document refuses the edit ([`ops::update_marks`]).
    fn apply(&mut self, document: &mut Document, change: Change) -> Result<usize, ops::OpError> {
        if self.applied == Some(change) {
            return Ok(0);
        }
        self.applied = Some(change);
        let (marks, before) = (&self.marks, &self.before);
        ops::update_marks(document, marks, |mark, settings| {
            let Some(was) = marks
                .binary_search(&mark)
                .ok()
                .and_then(|at| before.get(at))
            else {
                return;
            };
            let mut mirrored = was.mirrored.iter();
            for (object, before) in settings.objects.iter_mut().zip(&was.mark.objects) {
                transformed(object, before, change, &mut mirrored);
            }
        })
    }
}

/// Makes `object` what `was` turned or scaled by `change` gives, the objects at its gap's ends
/// with it; `mirrored` tells, depth first, the objects that show mirrored, which turn the other
/// way.
fn transformed(
    object: &mut MarkObject,
    was: &MarkObject,
    change: Change,
    mirrored: &mut core::slice::Iter<'_, bool>,
) {
    let mirror = mirrored.next().copied().unwrap_or(false);
    match change {
        Change::Rotate(angle) => {
            object.rotation = was.rotation + if mirror { -angle } else { angle };
        }
        Change::Scale(factors) => {
            object.size = was.size * factors.x;
            object.width = was.width * factors.y;
        }
        Change::Move(_) => {}
    }
    for (objects, were) in object.gap_objects.iter_mut().zip(&was.gap_objects) {
        for (object, was) in objects.iter_mut().zip(were) {
            transformed(object, was, change, mirrored);
        }
    }
}

#[cfg(test)]
mod tests;

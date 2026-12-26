//! Cutting the Node Graph's links (#405): Ctrl with the right button dragged draws a dashed line
//! where the pointer goes; releasing the button removes the links the line crosses, as one step
//! (*Cut Links*). Escape ends it with nothing cut, and a line crossing no link changes nothing.
//! The line is kept in graph units, so that it stays on the links it crosses should the view
//! move under it (the editor's area resized).

use koebi_core::input::{ModifierKey, MouseButton};
use koebi_core::{Rect, Vec2};
use koebi_doc::session::RunError;
use koebi_doc::{LinkId, Session, ops};
use koebi_i18n::n_;
use koebi_input::{ActionDef, ActionKind, ButtonTrigger, Drag as DragTrigger, Hint, Shortcut};
use koebi_render::LinePrimitive;
use koebi_ui::{OperationEnd, PointerButton, Ui};

use super::links;
use super::select::to_graph;
use super::style::Style;
use super::{NODE_GRAPH, View};

/// Cuts the links a line drawn with the pointer crosses.
pub(crate) static CUT: ActionDef = ActionDef {
    id: "node-graph.cut-links",
    label: n_!("Cut Links"),
    description: n_!(
        "Draws a line where the pointer goes while the button is held; releasing it removes the \
        links the line crosses."
    ),
    context: NODE_GRAPH,
    defaults: &[
        Shortcut::button(MouseButton::Right, ButtonTrigger::Drag(DragTrigger::ANY))
            .with(ModifierKey::Ctrl),
    ],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 2)),
};

/// The name of a cut's undo step.
const CUT_LINKS: &str = n_!("Cut Links");

/// How far the pointer goes on screen, in logical pixels, before the line takes another point:
/// finer than the eye follows, coarser than every frame of a slow drag.
const STEP: f32 = 3.0;

/// What an editor's cutting keeps from frame to frame.
#[derive(Clone, Debug, Default)]
pub(super) struct Cutting {
    /// Where the secondary button went down over the canvas, in the editor's units, for a cut
    /// to come.
    press: Option<Vec2>,
    /// Whether a line is being drawn.
    is_drawing: bool,
    /// The line, in graph units: where the pointer went since the press.
    path: Vec<Vec2>,
    /// The links it crosses as it ends, reused from cut to cut.
    crossed: Vec<LinkId>,
}

impl Cutting {
    /// Whether a line is being drawn.
    pub(super) const fn is_cutting(&self) -> bool {
        self.is_drawing
    }

    /// Ends what is in progress, nothing cut: another document shows.
    pub(super) fn stop(&mut self) {
        self.press = None;
        self.is_drawing = false;
        self.path.clear();
    }
}

/// Draws and ends the cut of the view of `view` in the editor's `rect` this frame, as the action
/// and the pointer ask.
pub(super) fn update(ui: &mut Ui<'_>, view: &mut View, session: &mut Session, rect: Rect) {
    if view.cutting.is_drawing {
        cut(ui, view, session, rect);
        return;
    }
    if let Some(at) = ui
        .button_press_position(PointerButton::Secondary)
        .filter(|at| rect.contains(*at) && ui.pointer_is_free())
    {
        view.cutting.press = Some(at);
    }
    // A gesture running keeps the links as they are: no line to draw.
    let is_busy = session.owner().is_some();
    if ui.triggered(&CUT)
        && let Some(press) = view.cutting.press.take()
        && !is_busy
    {
        let pointer = ui.pointer().unwrap_or(press);
        let (from, to) = (point_of(view, rect, press), point_of(view, rect, pointer));
        let cutting = &mut view.cutting;
        cutting.path.clear();
        cutting.path.extend([from, to]);
        cutting.is_drawing = true;
        ui.hold_pointer();
        return;
    }
    if !ui.input().is_button_down(PointerButton::Secondary) {
        view.cutting.press = None;
    }
}

/// Where `at` on screen falls in the graph, kept within the editor's `rect`: past its edges the
/// graph does not show, and the line cuts nothing there.
fn point_of(view: &View, rect: Rect, at: Vec2) -> Vec2 {
    to_graph(view, rect, at.max(rect.min).min(rect.max))
}

/// The view's zoom, as the drawing takes it.
fn zoom_of(view: &View) -> f32 {
    #[allow(clippy::cast_possible_truncation, reason = "a zoom within its range")]
    let zoom = view.camera.zoom as f32;
    zoom
}

/// Keeps the line going this frame, or ends it: released, it cuts what it crosses.
fn cut(ui: &mut Ui<'_>, view: &mut View, session: &mut Session, rect: Rect) {
    let is_held = ui.input().is_button_down(PointerButton::Secondary);
    // The release ends the line without asking for the operation's keys: they would hold the
    // keyboard in the next frame.
    let end = if is_held { ui.operation() } else { None };
    if end == Some(OperationEnd::Cancelled) {
        view.cutting.stop();
        return;
    }
    let zoom = zoom_of(view);
    if let Some(pointer) = ui.pointer() {
        let point = point_of(view, rect, pointer);
        follow(&mut view.cutting.path, point, STEP / zoom);
    }
    if is_held && end.is_none() {
        ui.hold_pointer();
        return;
    }
    let cutting = &mut view.cutting;
    let bounds = bounds_of(&cutting.path);
    cutting.crossed.clear();
    if let Some(bounds) = bounds {
        let path = &cutting.path;
        let crossed =
            view.shapes.wires().iter().filter(|wire| {
                meets(&wire.bounds, &bounds) && links::crosses(&wire.curve, path, zoom)
            });
        cutting.crossed.extend(crossed.map(|wire| wire.link));
    }
    if !cutting.crossed.is_empty() {
        let crossed = &cutting.crossed;
        let done = session.run(CUT_LINKS, |document| {
            ops::remove_links(document, &view.path, crossed).map(|_| ())
        });
        match done {
            Ok(()) => {}
            Err(RunError::Busy(_)) => {
                koebi_core::debug!("a cut waits for another editor's gesture");
            }
            Err(RunError::Failed(error)) => {
                koebi_core::warn!("the links could not be cut: {error:?}");
            }
        }
    }
    cutting.stop();
}

/// Moves the end of `path` to `point`: its last point follows the pointer, and stays behind as
/// a point of the line once it lies `step` or more from the one before.
fn follow(path: &mut Vec<Vec2>, point: Vec2, step: f32) {
    match path.as_mut_slice() {
        [.., before, last] if (*last - *before).length() < step => *last = point,
        [.., last] if *last == point => {}
        _ => path.push(point),
    }
}

/// The smallest rectangle holding the points of `path`, if it has any.
fn bounds_of(path: &[Vec2]) -> Option<Rect> {
    let (&first, rest) = path.split_first()?;
    Some(
        rest.iter()
            .fold(Rect::from_min_max(first, first), |bounds, &point| {
                bounds.union(&Rect::from_min_max(point, point))
            }),
    )
}

/// Whether `a` and `b` share a point, their edges included: the bounds of a straight line have
/// no area.
fn meets(a: &Rect, b: &Rect) -> bool {
    a.min.x <= b.max.x && b.min.x <= a.max.x && a.min.y <= b.max.y && b.min.y <= a.max.y
}

/// Draws the line of `cutting`, in graph units, dashed as `style` says, at the same width on
/// screen whatever the zoom: dashes and gaps that look as long as each other, the round ends of
/// each dash included. A dash hardly longer than the line is wide draws it whole.
pub(super) fn draw(ui: &mut Ui<'_>, cutting: &Cutting, style: &Style) {
    if !cutting.is_drawing {
        return;
    }
    let scale = ui.scale().max(f32::EPSILON);
    let (width, dash) = (style.cut_width, style.cut_dash);
    // Each dash ends in half a width beyond its length, at both ends.
    let pattern = if dash - width < 0.5 {
        Pattern::SOLID
    } else {
        Pattern {
            on: (dash - width) / scale,
            off: (dash + width) / scale,
            lead: width * 0.5 / scale,
        }
    };
    let (width, color) = (width / scale, style.cut);
    dashes(&cutting.path, pattern, |from, to| {
        ui.scene()
            .push_line(&LinePrimitive::new(from, to, width, color));
    });
}

/// How a line is dashed, along its length.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pattern {
    /// Each dash's length.
    on: f32,
    /// Each gap's length.
    off: f32,
    /// The gap before the first dash.
    lead: f32,
}

impl Pattern {
    /// A dash as long as any line: the line whole.
    const SOLID: Self = Self {
        on: f32::INFINITY,
        off: 0.0,
        lead: 0.0,
    };
}

/// Calls `push` with the ends of each dash of the line through the points of `path`, dashed as
/// `pattern` says along the whole line, a piece at a time: a dash across a point of the line
/// comes in two. Pieces of no length, or of no finite length, are passed over.
fn dashes(path: &[Vec2], pattern: Pattern, mut push: impl FnMut(Vec2, Vec2)) {
    // Whether a dash goes on, and how much of it, or of the gap, is left.
    let (mut is_on, mut left) = (false, pattern.lead);
    for pair in path.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let length = (b - a).length();
        if !(length > 0.0 && length.is_finite()) {
            continue;
        }
        let along = |done: f32| a + (b - a) * (done / length);
        // Each turn ends a dash or a gap within this piece; then a whole one begins.
        let mut done = 0.0_f32;
        while length - done > left {
            let next = done + left;
            if is_on && next > done {
                push(along(done), along(next));
            }
            is_on = !is_on;
            (done, left) = (next, if is_on { pattern.on } else { pattern.off });
        }
        // The rest of the piece, within the dash or the gap going on.
        if is_on && length > done {
            push(along(done), b);
        }
        left = (left - (length - done)).max(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The dashes of `path` dashed as `pattern`, each its ends.
    fn dashed(path: &[Vec2], pattern: Pattern) -> Vec<(Vec2, Vec2)> {
        let mut out = Vec::new();
        dashes(path, pattern, |from, to| out.push((from, to)));
        out
    }

    fn at(x: f32) -> Vec2 {
        Vec2::new(x, 0.0)
    }

    const EVEN: Pattern = Pattern {
        on: 3.0,
        off: 3.0,
        lead: 0.0,
    };

    #[test]
    fn dashes_go_on_across_the_line_s_points() {
        // The gap begun on the first piece ends on the second.
        let path = [at(0.0), at(4.0), at(10.0)];
        assert_eq!(
            dashed(&path, EVEN),
            [(at(0.0), at(3.0)), (at(6.0), at(9.0))]
        );
        // A dash across a point comes in two pieces.
        let path = [at(0.0), at(2.0), at(5.0)];
        assert_eq!(
            dashed(&path, EVEN),
            [(at(0.0), at(2.0)), (at(2.0), at(3.0))]
        );
        // The lead first: a gap before the first dash.
        let lead = Pattern { lead: 1.0, ..EVEN };
        assert_eq!(dashed(&[at(0.0), at(5.0)], lead), [(at(1.0), at(4.0))]);
    }

    #[test]
    fn a_piece_ending_on_a_dash_s_end_or_of_no_length_draws_no_dot() {
        let path = [at(0.0), at(3.0), at(6.0), at(9.0)];
        assert_eq!(
            dashed(&path, EVEN),
            [(at(0.0), at(3.0)), (at(6.0), at(9.0))]
        );
        let path = [at(0.0), at(1.0), at(1.0), at(4.0)];
        assert_eq!(
            dashed(&path, EVEN),
            [(at(0.0), at(1.0)), (at(1.0), at(3.0))]
        );
        // A piece of no finite length is passed over, and the loop ends.
        let path = [at(0.0), at(f32::INFINITY), at(f32::NAN), at(2.0)];
        assert_eq!(dashed(&path, EVEN), []);
    }

    #[test]
    fn a_solid_pattern_draws_each_piece_whole() {
        let path = [at(0.0), at(4.0), Vec2::new(4.0, 7.0)];
        assert_eq!(
            dashed(&path, Pattern::SOLID),
            [(at(0.0), at(4.0)), (at(4.0), Vec2::new(4.0, 7.0))]
        );
    }

    #[test]
    fn the_line_s_end_follows_the_pointer_and_stays_behind_a_step_away() {
        let mut path = vec![at(0.0), at(1.0)];
        follow(&mut path, at(2.0), 3.0);
        assert_eq!(path, [at(0.0), at(2.0)]);
        follow(&mut path, at(3.0), 3.0);
        assert_eq!(path, [at(0.0), at(3.0)]);
        // Its last point a step away: it stays, and another follows.
        follow(&mut path, at(4.0), 3.0);
        assert_eq!(path, [at(0.0), at(3.0), at(4.0)]);
        follow(&mut path, at(4.0), 3.0);
        assert_eq!(path, [at(0.0), at(3.0), at(4.0)]);
    }

    #[test]
    fn a_straight_line_s_bounds_meet_what_they_touch() {
        let line = bounds_of(&[Vec2::new(5.0, 0.0), Vec2::new(5.0, 10.0)]).expect("bounds");
        let link = Rect::from_min_max(Vec2::new(0.0, 4.0), Vec2::new(10.0, 4.0));
        assert!(meets(&line, &link));
        let beside = Rect::from_min_max(Vec2::new(6.0, 0.0), Vec2::new(9.0, 10.0));
        assert!(!meets(&line, &beside));
        assert_eq!(bounds_of(&[]), None);
    }
}

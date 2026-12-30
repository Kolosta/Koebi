//! The links as the Node Graph draws them, under the nodes: a curve leaving its output to the
//! right and entering its input from the left. An invalid link (ADR 0028), kept in the
//! document, is drawn in the error color, and so is one giving Paint to Geometry a paint that
//! covers no region (ADR 0043); the pointer resting on it says why.

use koebi_core::{Color, Rect, Vec2};
use koebi_doc::ops::{self, Uncovered};
use koebi_doc::{Graph, Invalid, LinkId, LinkStatus, SocketType};
use koebi_i18n::{fill, tr};
use koebi_render::LinePrimitive;
use koebi_ui::Ui;

use super::node::Shapes;
use super::style::Style;
use crate::editors::node_names::type_name;

/// The most segments of one curve, an even number.
const MOST_SEGMENTS: usize = 48;

/// How many logical pixels on screen one segment of a curve spans at most.
const SEGMENT_LENGTH: f32 = 8.0;

/// Draws every link of `graph` laid out in `shapes`, in graph units, but `skip`, the link being
/// moved, and those outside `seen`, the graph the editor shows: a link holds no component, so
/// whatever holds the input, it is skipped there. Returns the link giving nothing
/// ([`gives_nothing`]) the pointer lies on, if any.
pub(super) fn draw(
    ui: &mut Ui<'_>,
    shapes: &Shapes,
    style: &Style,
    (skip, seen): (Option<LinkId>, Rect),
) -> Option<LinkId> {
    let scale = ui.scale();
    // How near the pointer finds a link: a socket's size on screen.
    let reach = style.link_width * 0.5 + style.socket_size / scale.max(f32::EPSILON);
    let near = ui.pointer().map(|pointer| (pointer, reach));
    let mut hovered = None;
    for wire in shapes.wires() {
        if Some(wire.link) == skip
            || wire.bounds.intersection(&seen).is_none()
            || ui.is_hidden(wire.bounds)
        {
            continue;
        }
        #[cfg(test)]
        shapes.count_drawn(false);
        let color = if wire.gives_nothing {
            style.link_invalid
        } else {
            style.link
        };
        if push(ui, &wire.curve, color, style, near) && wire.gives_nothing {
            hovered = Some(wire.link);
        }
    }
    hovered
}

/// Draws `curve`, in graph units, in `color` at the links' width. Returns whether the point of
/// `near` lies within its distance of the curve.
pub(super) fn push(
    ui: &mut Ui<'_>,
    curve: &[Vec2; 4],
    color: Color,
    style: &Style,
    near: Option<(Vec2, f32)>,
) -> bool {
    let segments = segments(curve, ui.scale());
    let point = |k: usize| {
        #[allow(clippy::cast_precision_loss, reason = "a few segments")]
        let t = k as f32 / segments as f32;
        at(curve, t)
    };
    let mut is_near = false;
    for k in (0..segments).step_by(2) {
        let (a, b, c) = (point(k), point(k + 1), point(k + 2));
        let line = LinePrimitive::new(a, b, style.link_width, color).then(c);
        ui.scene().push_line(&line);
        is_near |= near.is_some_and(|(pointer, reach)| {
            distance(pointer, a, b).min(distance(pointer, b, c)) <= reach
        });
    }
    is_near
}

/// Whether `point` lies within `reach` of `curve`, the curve taken as drawn at `scale`, in
/// segments; all in graph units.
pub(super) fn is_near(curve: &[Vec2; 4], point: Vec2, reach: f32, scale: f32) -> bool {
    let segments = segments(curve, scale);
    let at_k = |k: usize| {
        #[allow(clippy::cast_precision_loss, reason = "a few segments")]
        let t = k as f32 / segments as f32;
        at(curve, t)
    };
    (0..segments).any(|k| distance(point, at_k(k), at_k(k + 1)) <= reach)
}

/// Whether `curve` crosses the line through the points of `path`, the curve taken as drawn at
/// `scale`, in segments; all in graph units.
pub(super) fn crosses(curve: &[Vec2; 4], path: &[Vec2], scale: f32) -> bool {
    let segments = segments(curve, scale);
    let point = |k: usize| {
        #[allow(clippy::cast_precision_loss, reason = "a few segments")]
        let t = k as f32 / segments as f32;
        at(curve, t)
    };
    // The curve lies within the bounds of its control points: a piece of the line beyond them
    // crosses none of its segments.
    let (low, high) = (curve.iter()).fold((curve[0], curve[0]), |(low, high), &p| {
        (low.min(p), high.max(p))
    });
    let is_near = |a: Vec2, b: Vec2| {
        let (min, max) = (a.min(b), a.max(b));
        min.x <= high.x && low.x <= max.x && min.y <= high.y && low.y <= max.y
    };
    path.windows(2)
        .filter(|pair| is_near(pair[0], pair[1]))
        .any(|pair| {
            (0..segments).any(|k| segments_meet((point(k), point(k + 1)), (pair[0], pair[1])))
        })
}

/// Whether the segments from `a` to `b` and from `c` to `d` meet: crossing, one's end on the
/// other, or overlapping along one line. A line drawn to a point of a link, or through it,
/// reaches it.
fn segments_meet((a, b): (Vec2, Vec2), (c, d): (Vec2, Vec2)) -> bool {
    // Which side of the line from `p` to `q` point `r` lies on: the sign of the turn.
    let side = |p: Vec2, q: Vec2, r: Vec2| (q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x);
    let (to_c, to_d) = (side(a, b, c), side(a, b, d));
    if to_c == 0.0 && to_d == 0.0 {
        // On one line: whether they overlap along it.
        let overlap = |p: f32, q: f32, r: f32, s: f32| p.min(q) <= r.max(s) && r.min(s) <= p.max(q);
        return overlap(a.x, b.x, c.x, d.x) && overlap(a.y, b.y, c.y, d.y);
    }
    to_c * to_d <= 0.0 && side(c, d, a) * side(c, d, b) <= 0.0
}

/// Whether `link` of `graph` gives its input nothing: it is invalid, or Paint to Geometry cannot
/// tell what its paint covers.
pub(super) fn gives_nothing(graph: &Graph, link: LinkId) -> bool {
    matches!(graph.status(link), Some(LinkStatus::Invalid(_)))
        || ops::uncovered(graph, link).is_some()
}

/// Why `link` of `graph` gives its input nothing, as its tooltip says; `None` when it does not
/// ([`gives_nothing`]).
pub(super) fn reason(graph: &Graph, link: LinkId) -> Option<String> {
    let Some(LinkStatus::Invalid(invalid)) = graph.status(link) else {
        let why = match ops::uncovered(graph, link)? {
            Uncovered::ViewStroke => tr(
                "This stroke is measured in the view's pixels: what it covers changes with the \
                zoom, so it gives no geometry.",
            ),
            Uncovered::Picture => tr(
                "A pattern or an instanced fill draws objects over a region: it covers none of \
                its own, so it gives no geometry.",
            ),
        };
        return Some(why.to_owned());
    };
    Some(match invalid {
        Invalid::Types {
            from: SocketType::Enum(_),
            to: SocketType::Enum(_),
        } => tr("This output's choices are not those of the input: the input keeps its own value.")
            .to_owned(),
        Invalid::Types {
            from: SocketType::Any,
            to,
        } => fill(
            // TRANSLATORS: {to} is the name of a socket type ("number", "color").
            tr(
                "An output of an unknown type does not connect to an input of type {to}: the \
                input keeps its own value.",
            ),
            &[("to", &type_name(to))],
        ),
        Invalid::Types { from, to } => fill(
            // TRANSLATORS: {from} and {to} are names of socket types ("number", "color").
            tr(
                "An output of type {from} does not connect to an input of type {to}: the input \
                keeps its own value.",
            ),
            &[("from", &type_name(from)), ("to", &type_name(to))],
        ),
        Invalid::Cycle => tr("This link closes a cycle: the input keeps its own value.").to_owned(),
    })
}

/// The control points of the curve from `from` to `to`: it leaves to the right and enters from
/// the left, its handles half the distance across long, `least` at least.
pub(super) fn curve(from: Vec2, to: Vec2, least: f32) -> [Vec2; 4] {
    let handle = ((to.x - from.x).abs() * 0.5).max(least * 0.5);
    [
        from,
        Vec2::new(from.x + handle, from.y),
        Vec2::new(to.x - handle, to.y),
        to,
    ]
}

/// The point of `curve` at `t`.
fn at(curve: &[Vec2; 4], t: f32) -> Vec2 {
    let u = 1.0 - t;
    curve[0] * (u * u * u)
        + curve[1] * (3.0 * u * u * t)
        + curve[2] * (3.0 * u * t * t)
        + curve[3] * (t * t * t)
}

/// How many segments draw `curve` at `scale` smoothly: an even number, two at least.
fn segments(curve: &[Vec2; 4], scale: f32) -> usize {
    let length = (curve[1] - curve[0]).length()
        + (curve[2] - curve[1]).length()
        + (curve[3] - curve[2]).length();
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a small positive count, clamped"
    )]
    let wanted = (length * scale / SEGMENT_LENGTH)
        .ceil()
        .clamp(2.0, MOST_SEGMENTS as f32) as usize;
    wanted.next_multiple_of(2)
}

/// The distance from `point` to the segment from `a` to `b`.
fn distance(point: Vec2, a: Vec2, b: Vec2) -> f32 {
    let along = b - a;
    let squared = along.dot(along);
    let t = if squared > 0.0 {
        ((point - a).dot(along) / squared).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (point - (a + along * t)).length()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_is_near_a_curve_within_its_reach_at_any_zoom() {
        let curve = curve(Vec2::ZERO, Vec2::new(200.0, 0.0), 48.0);
        for scale in [0.25, 1.0, 2.0] {
            let reach = 6.0 / scale;
            let (inside, outside) = (reach * 0.9, reach * 1.1);
            assert!(
                is_near(&curve, Vec2::new(100.0, inside), reach, scale),
                "{scale}"
            );
            assert!(
                !is_near(&curve, Vec2::new(100.0, outside), reach, scale),
                "{scale}"
            );
            // Past its ends too: a link ends at its sockets.
            assert!(
                !is_near(&curve, Vec2::new(-outside, 0.0), reach, scale),
                "{scale}"
            );
        }
    }

    #[test]
    fn a_curve_leaves_right_enters_left_and_bends_more_when_short() {
        let (from, to) = (Vec2::new(0.0, 0.0), Vec2::new(200.0, 100.0));
        let curve = curve(from, to, 48.0);
        assert_eq!(curve[1], Vec2::new(100.0, 0.0));
        assert_eq!(curve[2], Vec2::new(100.0, 100.0));
        assert_eq!(at(&curve, 0.0), from);
        assert_eq!(at(&curve, 1.0), to);
        // Backwards, its handles keep at least half the least length.
        let back = super::curve(to, from, 48.0);
        assert_eq!(back[1].x, 300.0);
        // Halfway, a symmetric curve passes through the middle.
        assert!((at(&curve, 0.5) - Vec2::new(100.0, 50.0)).length() < 1e-4);
    }

    #[test]
    fn a_path_crossing_a_curve_cuts_it_and_one_beside_it_does_not() {
        let bent = curve(Vec2::ZERO, Vec2::new(200.0, 100.0), 48.0);
        // Across its middle, from above to below.
        let across = [Vec2::new(90.0, 0.0), Vec2::new(110.0, 100.0)];
        assert!(crosses(&bent, &across, 1.0));
        // A path of several points, its last piece across the curve.
        let late = [
            Vec2::new(-50.0, 80.0),
            Vec2::new(-20.0, 90.0),
            Vec2::new(60.0, -40.0),
        ];
        assert!(crosses(&bent, &late, 1.0));
        // Through a point of it, or to one: the line reaches it.
        let flat = curve(Vec2::ZERO, Vec2::new(200.0, 0.0), 48.0);
        let through = [
            Vec2::new(100.0, -50.0),
            Vec2::new(100.0, 0.0),
            Vec2::new(100.0, 50.0),
        ];
        assert!(crosses(&flat, &through, 1.0));
        assert!(crosses(&flat, &through[..2], 1.0));
        // Beside it, or a single point: nothing.
        let beside = [Vec2::new(0.0, 60.0), Vec2::new(40.0, 100.0)];
        assert!(!crosses(&bent, &beside, 1.0));
        assert!(!crosses(&bent, &[Vec2::new(100.0, 50.0)], 1.0));
        assert!(!crosses(&bent, &[], 1.0));
    }

    #[test]
    fn segments_follow_the_length_on_screen() {
        let curve = curve(Vec2::ZERO, Vec2::new(400.0, 0.0), 48.0);
        assert_eq!(segments(&curve, 1.0), 48);
        assert_eq!(segments(&curve, 0.1), 6);
        assert_eq!(segments(&curve, 0.001), 2);
        assert_eq!(
            distance(Vec2::new(5.0, 3.0), Vec2::ZERO, Vec2::new(10.0, 0.0)),
            3.0
        );
        assert_eq!(
            distance(Vec2::new(-4.0, 3.0), Vec2::ZERO, Vec2::new(10.0, 0.0)),
            5.0
        );
    }
}

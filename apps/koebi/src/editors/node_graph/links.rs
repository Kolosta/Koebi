//! The links as the Node Graph draws them, under the nodes: a curve leaving its output to the
//! right and entering its input from the left. An invalid link (ADR 0028), kept in the
//! document, is drawn in the error color, and the pointer resting on it says why.

use koebi_core::{Color, Vec2};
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
/// moved. Returns the invalid link the pointer lies on, if any.
pub(super) fn draw(
    ui: &mut Ui<'_>,
    graph: &Graph,
    shapes: &Shapes,
    style: &Style,
    skip: Option<LinkId>,
) -> Option<LinkId> {
    let scale = ui.scale();
    // How near the pointer finds a link: a socket's size on screen.
    let reach = style.link_width * 0.5 + style.socket_size / scale.max(f32::EPSILON);
    let near = ui.pointer().map(|pointer| (pointer, reach));
    let mut hovered = None;
    for wire in shapes.wires() {
        if Some(wire.link) == skip || ui.is_hidden(wire.bounds) {
            continue;
        }
        let is_invalid = matches!(graph.status(wire.link), Some(LinkStatus::Invalid(_)));
        let color = if is_invalid {
            style.link_invalid
        } else {
            style.link
        };
        if push(ui, &wire.curve, color, style, near) && is_invalid {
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

/// Why `link` of `graph` is invalid, as its tooltip says; `None` for a valid one.
pub(super) fn reason(graph: &Graph, link: LinkId) -> Option<String> {
    let Some(LinkStatus::Invalid(invalid)) = graph.status(link) else {
        return None;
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

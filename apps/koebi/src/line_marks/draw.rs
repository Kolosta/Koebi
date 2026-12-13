//! How Line Mark mode draws over a viewport: the line aimed at, highlighted in one piece; the
//! marks' handles, turned along their lines, ringed when selected or aimed at; and see-through
//! ghosts of marks, where a click places one or where a sliding one began.

use koebi_core::{Color, Rect, Vec2};
use koebi_doc::Selection;
use koebi_doc::marks::MarkPhase;
use koebi_geom::{Point, Segment, Vector};
use koebi_render::{IconColors, IconPrimitive, RectPrimitive, Scene};

use super::{Aim, Aimed, LineMarkStyle, Lines};
use crate::elements::polyline;

impl Lines {
    /// Draws the line `aimed` at, highlighted, then the handles of the marks, the selected ones
    /// and the one `aimed` at ringed.
    pub(crate) fn draw(
        &self,
        scene: &mut Scene,
        selection: &Selection,
        aimed: Option<&Aimed>,
        to_screen: &dyn Fn(Point) -> Vec2,
        style: &LineMarkStyle,
    ) {
        let hovered = match aimed {
            Some(Aimed::Line(aim)) => {
                self.draw_line(scene, aim, to_screen, style);
                None
            }
            Some(Aimed::Mark(mark)) => Some(*mark),
            None => None,
        };
        for handle in &self.handles {
            let at = to_screen(handle.at);
            let color = style.color(handle.phase);
            let turn = to_screen(handle.at + handle.tangent) - at;
            draw_handle(
                scene,
                at,
                turn.y.atan2(turn.x),
                handle.phase,
                color,
                1.0,
                style,
            );
            let ring = if selection.contains_mark(handle.mark) {
                Some(style.selected)
            } else {
                (hovered == Some(handle.mark)).then_some(color)
            };
            if let Some(ring) = ring {
                let rect = Rect::from_center_size(at, Vec2::splat(style.ring));
                scene.push_rect(
                    &RectPrimitive::new(rect, Color::TRANSPARENT)
                        .with_border(style.ring_width, ring)
                        .with_corner_radius(style.ring / 2.0),
                );
            }
        }
    }

    /// Draws the contour of `aim`, highlighted: one line through its segments, a straight one
    /// in one piece, so that its see-through color does not darken where pieces meet.
    fn draw_line(
        &self,
        scene: &mut Scene,
        aim: &Aim,
        to_screen: &dyn Fn(Point) -> Vec2,
        style: &LineMarkStyle,
    ) {
        let Some(curve) = self
            .stroked
            .iter()
            .find(|line| line.object == aim.object)
            .and_then(|line| line.curves.contours().get(aim.contour))
        else {
            return;
        };
        let segments = curve.segments();
        let Some(first) = segments.first() else {
            return;
        };
        let points = segments.iter().flat_map(|segment| {
            let steps: u16 = if matches!(segment, Segment::Line(_)) {
                1
            } else {
                CURVE_STEPS
            };
            (1..=steps).map(move |step| to_screen(segment.eval(f64::from(step) / f64::from(steps))))
        });
        let start = to_screen(first.eval(0.0));
        polyline(
            scene,
            core::iter::once(start).chain(points),
            style.line_width,
            style.line,
        );
    }
}

/// The pieces a curved segment of the line aimed at is drawn with.
const CURVE_STEPS: u16 = 16;

/// Draws the ghost of a mark of `phase` at `point` of a line (in the world) whose unit tangent
/// is `tangent` there: its handle, see-through. Where a click places a mark, or where a sliding
/// one began.
pub(crate) fn draw_ghost(
    scene: &mut Scene,
    (point, tangent): (Point, Vector),
    phase: MarkPhase,
    to_screen: &dyn Fn(Point) -> Vec2,
    style: &LineMarkStyle,
) {
    let at = to_screen(point);
    let turn = to_screen(point + tangent) - at;
    let color = style.color(phase);
    draw_handle(
        scene,
        at,
        turn.y.atan2(turn.x),
        phase,
        color,
        style.ghost,
        style,
    );
}

/// Draws a handle of `phase` at `at` on screen, turned by `rotation` (radians) along the line,
/// in `color`, of `opacity`.
fn draw_handle(
    scene: &mut Scene,
    at: Vec2,
    rotation: f32,
    phase: MarkPhase,
    color: Color,
    opacity: f32,
    style: &LineMarkStyle,
) {
    let icon = match phase {
        MarkPhase::Neutral => koebi_icons::marks::HANDLE_NEUTRAL,
        MarkPhase::Dash => koebi_icons::marks::HANDLE_DASH,
        MarkPhase::Gap => koebi_icons::marks::HANDLE_GAP,
    };
    scene.push_icon(&IconPrimitive {
        rect: Rect::from_center_size(at, Vec2::splat(style.handle)),
        icon: icon.index(),
        colors: IconColors::zones(&[color, style.edge]),
        opacity,
        rotation,
    });
}

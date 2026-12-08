//! Curves drawn by hand ([ADR 0032]): the Curve tool's Free variant.
//!
//! - **While the button is down,** the pointer's path is gathered, a point each time the pointer
//!   has gone `component.viewport.freehand.tolerance` farther, and fitted with a few Bézier
//!   cubics that stray no farther from it ([`koebi_geom::fit`]), its corners kept sharp. The
//!   curve is the document's geometry from the press on, fitted again as the drawing goes, in
//!   the stroke new objects take; the pointer is held, and the operation's keys apply.
//! - **The release keeps it,** its origin in the middle of its bounds, selected alone and
//!   active: one undo step (*Draw free curve*). Released within reach of where it started
//!   (`component.viewport.pen.close-reach`) after going farther than twice that away, it is
//!   closed; a ring around the start says so beforehand.
//! - **Enter** keeps it as it is; **Escape**, Delete or the right button take it away. A click
//!   without a drag draws nothing.
//! - **Nothing snaps:** a hand draws where it goes.
//!
//! [ADR 0032]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0032-editing-across-editors.md

use koebi_core::Vec2;
use koebi_doc::NodeId;
use koebi_doc::ops::{self, Shape};
use koebi_geom::{Point, Spline, fit};
use koebi_i18n::n_;
use koebi_render::Scene;
use koebi_ui::{OperationEnd, PointerButton, Ui};

use super::pen::{add_curve, keep, pixels_per_unit, placed, ring};
use super::{CanvasInput, Drag, owner, stroked};

/// A curve being drawn by hand, from the press until the button is released.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Freehand {
    /// The tool drawing.
    tool: &'static str,
    /// The path object drawn.
    object: NodeId,
    /// The points the pointer went through, in document units; the first is the object's
    /// location while it is drawn.
    points: Vec<Point>,
    /// The last of them, in local units.
    last: Vec2,
    /// How far the curve may stray from them, in document units.
    tolerance: f64,
    /// How far the pointer went from the first point, at most, in local units.
    farthest: f32,
    /// Whether the release would close the curve.
    closing: bool,
}

impl Freehand {
    /// Starts drawing by hand for `tool`, from a press at `at`: its first point, and the path
    /// object holding it, added on the active page as the gesture of the viewport. `None` when
    /// another editor's gesture keeps the document as it is, or the document has no page.
    pub(crate) fn start(
        canvas: &mut CanvasInput<'_>,
        tool: &'static str,
        at: Vec2,
    ) -> Option<Self> {
        let point = (canvas.to_document)(at);
        let style = stroked(canvas.session.context().style);
        let object = add_curve(
            canvas,
            n_!("Draw free curve"),
            point,
            &style,
            Spline::Bezier,
        )?;
        let tolerance =
            f64::from(canvas.style.pen.freehand_tolerance) / pixels_per_unit(canvas, point);
        Some(Self {
            tool,
            object,
            points: vec![point],
            last: at,
            tolerance,
            farthest: 0.0,
            closing: false,
        })
    }

    /// The id of the tool drawing.
    pub(crate) const fn tool(&self) -> &'static str {
        self.tool
    }

    /// Follows the pointer to `at`: a point once it went as far as the tolerance from the last
    /// one, and the curve fitted again.
    fn follow(&mut self, canvas: &mut CanvasInput<'_>, at: Vec2) {
        let style = canvas.style.pen;
        if (at - self.last).length() < style.freehand_tolerance {
            return;
        }
        self.last = at;
        self.points.push((canvas.to_document)(at));
        let away = (at - (canvas.to_screen)(self.points[0])).length();
        self.farthest = self.farthest.max(away);
        self.closing = self.farthest > 2.0 * style.close_reach && away <= style.close_reach;
        let Some(document) = canvas.session.gesture(owner(canvas.editor)) else {
            return;
        };
        let fitted = fit(&self.points, self.tolerance, false);
        let shape = Shape::Path(placed(fitted, self.points[0]));
        if let Err(error) = ops::reshape(document, self.object, shape) {
            koebi_core::warn!("the curve drawn by hand could not change: {error:?}");
        }
    }

    /// Keeps the curve ([`keep`]), closed when the release closes it; a press that went no
    /// farther than `threshold` (local units) draws nothing.
    fn finish(&self, canvas: &mut CanvasInput<'_>, threshold: f32) {
        if self.farthest <= threshold || self.points.len() < 2 {
            canvas.session.cancel(owner(canvas.editor));
            return;
        }
        let fitted = fit(&self.points, self.tolerance, self.closing);
        keep(canvas.session, canvas.editor, self.object, fitted);
    }

    /// Draws what guides the drawing over the canvas: the ring around where the curve started,
    /// while the release would close it.
    pub(crate) fn draw(&self, scene: &mut Scene, canvas: &CanvasInput<'_>) {
        if self.closing
            && let Some(&first) = self.points.first()
        {
            ring(scene, (canvas.to_screen)(first), &canvas.style.pen);
        }
    }
}

/// Keeps `free` going this frame; `None` once the curve was kept or taken away.
pub(crate) fn going(
    ui: &mut Ui<'_>,
    canvas: &mut CanvasInput<'_>,
    mut free: Box<Freehand>,
) -> Option<Drag> {
    // The gesture ended elsewhere (another document was opened): nothing is left to draw.
    canvas.session.gesture(owner(canvas.editor))?;
    if let Some(at) = ui.pointer() {
        free.follow(canvas, at);
    }
    let threshold = ui.styles().input.drag_threshold;
    // The release keeps it, without asking for the operation's keys: they would hold the
    // keyboard in the next frame.
    if !ui.input().is_button_down(PointerButton::Primary) {
        free.finish(canvas, threshold);
        return None;
    }
    match ui.operation() {
        Some(OperationEnd::Cancelled) => {
            canvas.session.cancel(owner(canvas.editor));
            return None;
        }
        Some(OperationEnd::Confirmed) => {
            free.finish(canvas, threshold);
            return None;
        }
        None => {}
    }
    ui.hold_pointer();
    Some(Drag::Freehand(free))
}

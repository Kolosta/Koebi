//! Picking an object with the eyedropper (ADR 0032): a row of the Properties editor that reads
//! an object starts a session ([`Picking::start`]); while it lasts, every viewport and Outliner of
//! every window picks.
//!
//! - **Picking**: the viewports' canvases ([`canvas`]) and the Outliners' rows (their lists'
//!   [`koebi_ui::ListOptions::picking`]) take the clicks, the cursor a crosshair. A click on a
//!   canvas asks it what it shows there; a click on a row picks the object it shows or belongs
//!   to, and only the rows of objects that may stand light under the pointer. An object that
//!   may stand ends the session, and the row that asked sets it in one undo step
//!   ([`Picking::take`]); another object, or nothing, leaves the session going.
//! - **Finding the object**: meanwhile, the Outliners scroll and fold, the viewports pan and
//!   zoom, and their tools rest.
//! - **Giving up**: the operation's cancel ([`koebi_ui::OPERATION_CANCEL`]: Escape, Delete, a
//!   secondary press), first wherever the pointer is ([`Ui::session`]); a press anywhere but on
//!   a viewport or an Outliner ([`elsewhere`]); a question of a window's; or the window of the
//!   row that asked closing ([`Picking::forget`]). The session ends, picking nothing.
//! - **Windows**: the row that asked lies in the window it was drawn in ([`Picking::enter`]);
//!   what a session picks reaches it in that window's next frame, or is dropped. Every window
//!   draws again when a session starts or ends ([`Picking::revision`]).
//!
//! The color picker's eyedropper ([`Ui::start_screen_pick`]) is another session: it reads the
//! pixels of the screen where this one asks the canvases and the Outliners what they show.

use koebi_core::input::CursorShape;
use koebi_core::{Rect, Vec2};
use koebi_doc::NodeId;
use koebi_platform::WindowId;
use koebi_ui::{Layer, OperationEnd, Ui, WidgetId};
use koebi_workspace::EditorId;

use crate::canvas::CanvasViews;

/// The widgets taking the presses outside the viewports and the Outliners while a session
/// lasts, one per rectangle of the rest of the window.
const ELSEWHERE: WidgetId = WidgetId::new("picking.elsewhere");

/// The widget a viewport takes the clicks of a session with, under its id.
const TARGET: u64 = u64::from_le_bytes(*b"pick-tgt");

/// The row that started a session: the window it lies in, the widget of its eyedropper and the
/// node it reads an object for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Asker {
    /// The window it was drawn in ([`Picking::enter`]).
    window: Option<WindowId>,
    /// The row's widget.
    row: WidgetId,
    /// The node the row reads an object for.
    node: NodeId,
}

/// An object picked, until the row that asked takes it.
#[derive(Clone, Copy, Debug)]
struct Picked {
    asker: Asker,
    object: NodeId,
    /// Whether a whole frame of the row's window drew since: the next one drops it.
    offered: bool,
}

/// The eyedropper's session, for every window, and what it picked until the row that asked
/// reads it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Picking {
    /// The window drawing.
    drawing: Option<WindowId>,
    /// The row that started the session, while it lasts.
    asker: Option<Asker>,
    /// The objects that may stand in the row, sorted.
    allowed: Vec<NodeId>,
    /// The viewport that asked its canvas what lies under a click, and its window, while the
    /// answer is due.
    asking: Option<(Option<WindowId>, EditorId)>,
    /// The object picked, for the row that asked.
    picked: Option<Picked>,
    /// The areas of the window drawing taking the session's clicks: its viewports and
    /// Outliners, in its logical pixels.
    targets: Vec<Rect>,
    /// The rest of the window, which takes its presses; kept from frame to frame.
    rest: Vec<Rect>,
    /// Counts the sessions started and ended.
    revision: u64,
}

impl Picking {
    /// Window `window` draws next: the rows asking and the viewports picking in its frame lie
    /// in it.
    pub(crate) const fn enter(&mut self, window: WindowId) {
        self.drawing = Some(window);
    }

    /// The asker for the row of widget `row` (in the window drawing) reading an object for
    /// `node`.
    pub(crate) const fn asker(&self, row: WidgetId, node: NodeId) -> Asker {
        Asker {
            window: self.drawing,
            row,
            node,
        }
    }

    /// Starts a session for `asker`, in which the objects of `allowed` (sorted) may be picked;
    /// one at a time: it ends the one before.
    pub(crate) fn start(&mut self, asker: Asker, allowed: &[NodeId]) {
        self.asker = Some(asker);
        self.allowed.clear();
        self.allowed.extend_from_slice(allowed);
        self.asking = None;
        self.picked = None;
        self.revision += 1;
    }

    /// Ends the session, picking nothing.
    pub(crate) fn cancel(&mut self) {
        if self.asker.take().is_some() {
            self.revision += 1;
        }
        self.asking = None;
    }

    /// Window `window` closed: the session its row started ends, and what it picked for it, or
    /// what one of its viewports asked, goes.
    pub(crate) fn forget(&mut self, window: WindowId) {
        let window = Some(window);
        if self.asker.is_some_and(|asker| asker.window == window) {
            self.cancel();
        }
        if self
            .picked
            .is_some_and(|picked| picked.asker.window == window)
        {
            self.picked = None;
        }
        if self.asking.is_some_and(|(asking, _)| asking == window) {
            self.asking = None;
        }
    }

    /// Whether a session lasts.
    pub(crate) const fn is_picking(&self) -> bool {
        self.asker.is_some()
    }

    /// Whether `asker` started the session that lasts.
    pub(crate) fn asks(&self, asker: Asker) -> bool {
        self.asker == Some(asker)
    }

    /// Whether `object` may be picked in the session that lasts.
    pub(crate) fn allows(&self, object: NodeId) -> bool {
        self.is_picking() && self.allowed.binary_search(&object).is_ok()
    }

    /// Picks `object`: when it may stand in the row, the session ends with it. Returns whether
    /// it did.
    pub(crate) fn pick(&mut self, object: NodeId) -> bool {
        let Some(asker) = self.asker.filter(|_| self.allows(object)) else {
            return false;
        };
        self.picked = Some(Picked {
            asker,
            object,
            offered: false,
        });
        self.cancel();
        true
    }

    /// The object picked for `asker`, once.
    pub(crate) fn take(&mut self, asker: Asker) -> Option<NodeId> {
        let picked = self.picked.filter(|picked| picked.asker == asker)?;
        self.picked = None;
        Some(picked.object)
    }

    /// `area` (in the window's logical pixels) takes the session's clicks this frame: a
    /// viewport's or an Outliner's, which presses there do not end.
    pub(crate) fn target(&mut self, area: Rect) {
        if self.is_picking() {
            self.targets.push(area);
        }
    }

    /// Changes whenever a session starts or ends: every window draws again.
    pub(crate) const fn revision(&self) -> u64 {
        self.revision
    }
}

/// At the end of a frame of the window drawing (`window`, its area in logical pixels): drops
/// what was picked for one of its rows that did not take it in the frame after, and while a
/// session lasts, takes the presses outside the viewports and the Outliners, which end it, and
/// keeps the operation's keys first.
pub(crate) fn elsewhere(ui: &mut Ui<'_>, window: Rect, picking: &mut Picking) {
    if let Some(picked) = &mut picking.picked
        && picked.asker.window == picking.drawing
    {
        if picked.offered {
            picking.picked = None;
        } else {
            picked.offered = true;
        }
    }
    if !picking.is_picking() {
        picking.targets.clear();
        return;
    }
    let ended = ui.session();
    outside(window, &picking.targets, &mut picking.rest);
    picking.targets.clear();
    let rest = &picking.rest;
    let pressed = ui.on_layer(Layer::MODAL, |ui| {
        let mut pressed = false;
        for (index, &rect) in rest.iter().enumerate() {
            let response = ui.interact(ELSEWHERE.with(index as u64), rect);
            pressed |= response.pressed || response.secondary_pressed;
        }
        pressed
    });
    if pressed || ended == Some(OperationEnd::Cancelled) {
        picking.cancel();
    }
}

/// Reads the answer of the canvas of viewport `editor` to a click of the session, when it asked
/// one in the window drawing: an object that may stand ends the session.
pub(crate) fn answer(editor: EditorId, views: &mut CanvasViews, picking: &mut Picking) {
    if picking.asking == Some((picking.drawing, editor))
        && let Some(found) = views.picked(editor)
    {
        picking.asking = None;
        if let Some(object) = found.object() {
            picking.pick(object);
        }
    }
}

/// Over the canvas `area` of viewport `editor`, under `id`, while a session lasts, below what
/// floats over the canvas: the cursor a crosshair, a click asking the canvas what it shows
/// under it (`pixel_at`, the physical pixel of its target at a point) within `reach` physical
/// pixels.
pub(crate) fn canvas(
    ui: &mut Ui<'_>,
    (id, editor): (WidgetId, EditorId),
    (area, pixel_at): (Rect, &dyn Fn(Vec2) -> Option<[f64; 2]>),
    (views, reach): (&mut CanvasViews, f64),
    picking: &mut Picking,
) {
    if !picking.is_picking() || area.width() <= 0.0 || area.height() <= 0.0 {
        return;
    }
    let response = ui.interact_with_cursor(id.with(TARGET), area, CursorShape::Crosshair);
    if response.clicked
        && let Some(pixel) = ui.pointer().and_then(pixel_at)
    {
        views.pick(editor, pixel, reach);
        picking.asking = Some((picking.drawing, editor));
        // The canvas answers before the next frame.
        ui.request_redraw_after(core::time::Duration::ZERO);
    }
}

/// The parts of `area` outside every rectangle of `holes`, as rectangles, replacing the content
/// of `out`: bands between the holes' edges, cut where holes cross them.
fn outside(area: Rect, holes: &[Rect], out: &mut Vec<Rect>) {
    out.clear();
    let mut top = area.min.y;
    while top < area.max.y {
        let bottom = holes
            .iter()
            .flat_map(|hole| [hole.min.y, hole.max.y])
            .filter(|&y| y > top)
            .fold(area.max.y, f32::min);
        // A hole either crosses the whole band or misses it: the band ends at its edges.
        let crossing = |hole: &&Rect| hole.min.y <= top && hole.max.y >= bottom;
        let mut x = area.min.x;
        while x < area.max.x {
            let next = holes
                .iter()
                .filter(crossing)
                .filter(|hole| hole.max.x > x)
                .min_by(|a, b| a.min.x.total_cmp(&b.min.x));
            let end = next.map_or(area.max.x, |hole| hole.min.x.min(area.max.x));
            if end > x {
                out.push(Rect::from_min_max(
                    Vec2::new(x, top),
                    Vec2::new(end, bottom),
                ));
            }
            x = next.map_or(area.max.x, |hole| hole.max.x);
        }
        top = bottom;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(count: u64) -> Vec<NodeId> {
        (1..=count).map(NodeId).collect()
    }

    #[test]
    fn a_session_ends_with_an_object_that_may_stand_for_the_row_that_asked() {
        let objects = ids(3);
        let mut picking = Picking::default();
        picking.enter(WindowId(1));
        let asker = picking.asker(WidgetId::new("row"), objects[0]);
        let other = picking.asker(WidgetId::new("other"), objects[0]);
        assert!(!picking.is_picking() && !picking.allows(objects[1]));
        picking.start(asker, &objects[1..]);
        let started = picking.revision();
        assert!(picking.asks(asker) && !picking.asks(other));
        // One that may not stand leaves the session going.
        assert!(!picking.pick(objects[0]));
        assert!(picking.is_picking());
        assert!(picking.pick(objects[2]));
        assert!(!picking.is_picking());
        assert_ne!(picking.revision(), started);
        assert_eq!(picking.take(other), None);
        assert_eq!(picking.take(asker), Some(objects[2]));
        assert_eq!(picking.take(asker), None);
        // Cancelled, it picks nothing.
        picking.start(asker, &objects);
        picking.cancel();
        assert!(!picking.is_picking() && !picking.pick(objects[1]));
        assert_eq!(picking.take(asker), None);
    }

    /// Review of the eyedropper: a pick waited for its row forever, and a row of the same id
    /// in a window opened later took it.
    #[test]
    fn a_pick_belongs_to_the_window_of_the_row_that_asked() {
        let objects = ids(2);
        let mut picking = Picking::default();
        picking.enter(WindowId(1));
        let asker = picking.asker(WidgetId::new("row"), objects[0]);
        picking.start(asker, &objects);
        // Its window closes: the session ends.
        picking.forget(WindowId(2));
        assert!(picking.is_picking());
        picking.forget(WindowId(1));
        assert!(!picking.is_picking());
        // A row of the same widget in another window is another asker.
        picking.start(asker, &objects);
        assert!(picking.pick(objects[1]));
        picking.enter(WindowId(2));
        let elsewhere = picking.asker(WidgetId::new("row"), objects[0]);
        assert_ne!(elsewhere, asker);
        assert_eq!(picking.take(elsewhere), None);
        picking.forget(WindowId(1));
        assert_eq!(picking.take(asker), None, "gone with its window");
    }

    #[test]
    fn the_rest_of_a_window_lies_around_its_targets_without_covering_them() {
        let rect = |x0: f32, y0: f32, x1: f32, y1: f32| {
            Rect::from_min_max(Vec2::new(x0, y0), Vec2::new(x1, y1))
        };
        let area = rect(0.0, 0.0, 100.0, 80.0);
        let holes = [rect(10.0, 20.0, 40.0, 60.0), rect(50.0, -5.0, 90.0, 70.0)];
        let mut rest = Vec::new();
        outside(area, &holes, &mut rest);
        for y in 0..80_u8 {
            for x in 0..100_u8 {
                let point = Vec2::new(f32::from(x) + 0.5, f32::from(y) + 0.5);
                let in_holes = holes.iter().any(|hole| hole.contains(point));
                let in_rest = rest.iter().filter(|part| part.contains(point)).count();
                assert_eq!(in_rest, usize::from(!in_holes), "at {point:?}");
            }
        }
        // Without targets, the whole window.
        outside(area, &[], &mut rest);
        assert_eq!(rest, [area]);
    }
}

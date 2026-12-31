//! Picking an object with the eyedropper (ADR 0032): an object field that reads an object (a
//! row of the Properties editor, a field of a Node Graph's node) starts a session
//! ([`Picking::start`]); while it lasts, every viewport and Outliner of every window picks.
//!
//! - **Picking**: the viewports' canvases ([`canvas`]) and the Outliners' rows (their lists'
//!   [`koebi_ui::ListOptions::picking`]) take the clicks, the cursor a crosshair. A click on a
//!   canvas asks it what it shows there; a click on a row picks the object it shows or belongs
//!   to, and only the rows of objects that may stand light under the pointer. An object that
//!   may stand ends the session, and the row that asked sets it in one undo step
//!   ([`Picking::take`]); another object, or nothing, leaves the session going.
//! - **Finding the object**: meanwhile, the Outliners scroll, fold and search, their bars'
//!   tools working; the viewports pan and zoom, their tools resting, their palettes and redo
//!   panels hidden. What floats (a menu the canvas's sidebar opened) works as ever. After the
//!   operation's keys, the shortcuts of what lies under the pointer run over a canvas or an
//!   Outliner, and the window's elsewhere.
//! - **Giving up**: the operation's keys ([`koebi_ui::OPERATION_CANCEL`]: Escape, Delete, a
//!   secondary press; [`koebi_ui::OPERATION_CONFIRM`]: Enter), first wherever the pointer is
//!   ([`Ui::session`]); a press anywhere but on a viewport's canvas or an Outliner ([`elsewhere`]),
//!   the row's eyedropper among them; a question of a window's ([`Picking::give_way`]); the row
//!   that asked no longer drawn, its window closing ([`Picking::forget`]), or another document
//!   shown. The session ends, picking nothing.
//! - **Windows**: the row that asked lies in the window it was drawn in ([`Picking::enter`]);
//!   what a session picks reaches it in that window's next frame, or is dropped. The window
//!   where a session starts or ends draws again at once, the others as they see
//!   [`Picking::revision`] change.
//!
//! The color picker's eyedropper ([`Ui::start_screen_pick`]) is another session: it reads the
//! pixels of the screen where this one asks the canvases and the Outliners what they show.

use core::time::Duration;

use koebi_core::input::CursorShape;
use koebi_core::{Rect, Vec2};
use koebi_doc::NodeId;
use koebi_platform::WindowId;
use koebi_ui::{Ui, WidgetId};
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

#[cfg(test)]
impl Asker {
    /// The asker for a row of widget `row` drawn in `window`, reading an object for `node`: in
    /// the tests of an editor, a Properties row in another window than theirs.
    pub(crate) const fn in_window(window: WindowId, row: WidgetId, node: NodeId) -> Self {
        Self {
            window: Some(window),
            row,
            node,
        }
    }
}

/// The window the tests of an editor draw, and the one the row asking lies in.
#[cfg(test)]
pub(crate) const TEST_WINDOWS: [WindowId; 2] = [WindowId(1), WindowId(2)];

/// An object picked, until the row that asked takes it.
#[derive(Clone, Copy, Debug)]
struct Picked {
    asker: Asker,
    object: NodeId,
    /// Whether it was picked in the frame of the row's window that draws: the row reads it in
    /// the next one.
    pending: bool,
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
    /// Whether the row that asked was drawn in the frame of its window drawing.
    kept: bool,
    /// The generation of the document shown ([`crate::document::DocumentState::generation`]):
    /// another ends the session.
    generation: u64,
    /// Counts the sessions started and ended.
    revision: u64,
    /// The revision when the frame of the window drawing began.
    entered: u64,
}

impl Picking {
    /// Window `window` draws next, showing generation `generation` of the document: the rows
    /// asking and the viewports picking in its frame lie in it. Another document than the
    /// session's ends it, and drops what it picked.
    pub(crate) fn enter(&mut self, window: WindowId, generation: u64) {
        self.drawing = Some(window);
        if generation != self.generation {
            self.generation = generation;
            self.cancel();
            self.picked = None;
        }
        self.entered = self.revision;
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
        self.kept = true;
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

    /// Whether a session lasts or an object it picked waits for its row to read it.
    pub(crate) const fn is_busy(&self) -> bool {
        self.asker.is_some() || self.picked.is_some()
    }

    /// Whether `asker` started the session that lasts.
    pub(crate) fn asks(&self, asker: Asker) -> bool {
        self.asker == Some(asker)
    }

    /// `asker` is drawn in this frame: the session it started goes on. The row that asked
    /// calls it every frame; one not drawn in a frame of its window ends its session.
    pub(crate) fn keep(&mut self, asker: Asker) {
        if self.asks(asker) {
            self.kept = true;
        }
    }

    /// Something modal shows over the window drawing (a question): the session ends, and the
    /// window draws again without it.
    pub(crate) fn give_way(&mut self, ui: &mut Ui<'_>) {
        if self.is_picking() {
            self.cancel();
            ui.request_redraw_after(Duration::ZERO);
        }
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
            pending: asker.window == self.drawing,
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
    /// viewport's canvas or an Outliner, which presses there do not end. Kept whether a
    /// session lasts or not: one that starts later in the frame lies around them.
    pub(crate) fn target(&mut self, area: Rect) {
        self.targets.push(area);
    }

    /// Changes whenever a session starts or ends: every window draws again.
    pub(crate) const fn revision(&self) -> u64 {
        self.revision
    }

    /// The frame of the window drawing ends: what was picked for one of its rows and not read
    /// in the frame after goes, and the session ends when its row was not drawn. Returns
    /// whether a session started or ended since the frame began: the window draws again.
    fn end_frame(&mut self) -> bool {
        self.targets.clear();
        if let Some(picked) = &mut self.picked
            && picked.asker.window == self.drawing
        {
            if picked.pending {
                picked.pending = false;
            } else {
                self.picked = None;
            }
        }
        if self.asker.is_some_and(|asker| asker.window == self.drawing) {
            if !self.kept {
                self.cancel();
            }
            self.kept = false;
        }
        self.revision != self.entered
    }
}

/// At the end of a frame of the window drawing (`window`, its area in logical pixels), in its
/// zone, on its base layer, after all that lies there: while a session lasts, keeps the
/// operation's keys first, and takes the presses outside the viewports' canvases and the
/// Outliners, which end it, below what floats. Then ends the frame ([`Picking::end_frame`]),
/// the window drawing again at once when a session started or ended in it.
pub(crate) fn elsewhere(ui: &mut Ui<'_>, window: Rect, picking: &mut Picking) {
    if picking.is_picking() {
        let ended = ui.session();
        outside(window, &picking.targets, &mut picking.rest);
        let mut pressed = false;
        for (index, &rect) in picking.rest.iter().enumerate() {
            let response = ui.interact(ELSEWHERE.with(index as u64), rect);
            pressed |= response.pressed || response.secondary_pressed;
        }
        if pressed || ended.is_some() {
            picking.cancel();
        }
    }
    if picking.end_frame() {
        ui.request_redraw_after(Duration::ZERO);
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
/// floats over the canvas: the cursor a crosshair, a press asking the canvas what it shows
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
    if response.pressed
        && let Some(pixel) = ui.press_position().and_then(pixel_at)
    {
        views.pick(editor, pixel, reach);
        picking.asking = Some((picking.drawing, editor));
        // The canvas answers before the next frame.
        ui.request_redraw_after(Duration::ZERO);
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
    use koebi_design::DesignSystem;
    use koebi_input::Context;
    use koebi_render::Scene;
    use koebi_ui::{Input, Layer, OPERATION, Styles, UiState};

    use super::*;

    fn ids(count: u64) -> Vec<NodeId> {
        (1..=count).map(NodeId).collect()
    }

    /// The zone of the window's own shortcuts.
    const WINDOW_ZONE: Context = Context::new("window");

    /// A window 200 by 100, its left half a target, frame by frame.
    struct Window {
        styles: Styles,
        state: UiState,
        input: Input,
        scene: Scene,
    }

    impl Window {
        const AREA: Rect = Rect::from_min_max(Vec2::ZERO, Vec2::new(200.0, 100.0));
        const TARGET: Rect = Rect::from_min_max(Vec2::ZERO, Vec2::new(100.0, 100.0));

        fn new() -> Self {
            let design = DesignSystem::new(&koebi_tokens::KOEBI).expect("Koebi's schema is valid");
            Self {
                styles: Styles::resolve(&design),
                state: UiState::new(),
                input: Input::new(),
                scene: Scene::new(),
            }
        }

        /// A frame of window 1 showing generation `generation`, in which `draw` runs after the
        /// target is drawn, as a Properties row drawn last; returns whether the window asked to
        /// draw again at once.
        fn frame(
            &mut self,
            picking: &mut Picking,
            generation: u64,
            draw: impl FnOnce(&mut Picking),
        ) -> bool {
            self.frame_with(picking, generation, |_, picking| draw(picking))
        }

        /// [`Window::frame`], `draw` drawing too, all in the window's zone.
        fn frame_with(
            &mut self,
            picking: &mut Picking,
            generation: u64,
            draw: impl FnOnce(&mut Ui<'_>, &mut Picking),
        ) -> bool {
            self.scene.clear();
            self.state.set_window(Self::AREA);
            picking.enter(TEST_WINDOWS[0], generation);
            {
                let mut ui = Ui::new(&mut self.scene, &self.styles, &self.input, &mut self.state);
                ui.zone(Self::AREA, WINDOW_ZONE, |ui| {
                    picking.target(Self::TARGET);
                    draw(ui, picking);
                    elsewhere(ui, Self::AREA, picking);
                });
            }
            let now = self.input.time();
            self.input.end_frame();
            self.state.redraw_at().is_some_and(|at| at <= now)
        }
    }

    /// Review of the eyedropper: a session started late in a frame left the targets drawn
    /// before it out of that frame, so that the next press there, which no frame between
    /// showed on touch, ended it; and the window kept its look until the next input.
    #[test]
    fn a_session_started_late_in_a_frame_spares_the_targets_and_draws_again_at_once() {
        let objects = ids(2);
        let (mut window, mut picking) = (Window::new(), Picking::default());
        window.frame(&mut picking, 0, |_| {});
        let asker = picking.asker(WidgetId::new("row"), objects[0]);
        let started = window.frame(&mut picking, 0, |picking| {
            picking.start(asker, &objects);
        });
        assert!(started, "the window draws again with the session");
        // A tap on the target, the next frame: the session goes on.
        window.input.primary_button(true, Window::TARGET.center());
        let kept = |picking: &mut Picking| picking.keep(asker);
        window.frame(&mut picking, 0, kept);
        assert!(picking.is_picking());
        window.input.primary_button(false, Window::TARGET.center());
        window.frame(&mut picking, 0, kept);
        // Going on, it asks for no frame of its own: steady frames stay idle.
        assert!(!window.frame(&mut picking, 0, kept));
        // Elsewhere, it ends, and the window draws again without it.
        let beside = Window::TARGET.center() + Vec2::new(100.0, 0.0);
        window.input.pointer_moved(beside);
        window.frame(&mut picking, 0, kept);
        window.input.primary_button(true, beside);
        assert!(
            window.frame(&mut picking, 0, kept),
            "drawn again once ended"
        );
        assert!(!picking.is_picking());
    }

    /// Review of the eyedropper: Enter confirmed the operation, which then lost its keys while
    /// the session went on.
    #[test]
    fn the_operation_s_confirm_ends_the_session_as_its_cancel_does() {
        let objects = ids(2);
        let (mut window, mut picking) = (Window::new(), Picking::default());
        picking.enter(TEST_WINDOWS[0], 0);
        for end in [&koebi_ui::OPERATION_CONFIRM, &koebi_ui::OPERATION_CANCEL] {
            let asker = picking.asker(WidgetId::new("row"), objects[0]);
            window.frame(&mut picking, 0, |picking| picking.start(asker, &objects));
            window.input.trigger(end);
            window.frame(&mut picking, 0, |picking| picking.keep(asker));
            assert!(!picking.is_picking(), "{}", end.id);
        }
    }

    /// Review of the eyedropper: a session outlived the row that asked, deleted or folded, and
    /// the document it was started in, whose node ids another may share.
    #[test]
    fn a_session_ends_with_its_row_or_its_document() {
        let objects = ids(2);
        let (mut window, mut picking) = (Window::new(), Picking::default());
        picking.enter(TEST_WINDOWS[0], 0);
        let asker = picking.asker(WidgetId::new("row"), objects[0]);
        window.frame(&mut picking, 0, |picking| picking.start(asker, &objects));
        // Drawn, the row keeps it; not drawn in a frame of its window, it ends.
        window.frame(&mut picking, 0, |picking| picking.keep(asker));
        assert!(picking.is_picking());
        assert!(window.frame(&mut picking, 0, |_| {}));
        assert!(!picking.is_picking());
        // A frame of another window leaves it going.
        window.frame(&mut picking, 0, |picking| picking.start(asker, &objects));
        picking.enter(TEST_WINDOWS[1], 0);
        assert!(!picking.end_frame());
        assert!(picking.is_picking());
        // Another document shown: it ends, though its row is drawn, before the frame draws
        // (which then needs no other).
        window.frame(&mut picking, 0, |picking| picking.keep(asker));
        assert!(picking.is_picking());
        assert!(!window.frame(&mut picking, 1, |picking| picking.keep(asker)));
        assert!(!picking.is_picking());
        // And what it picked goes, before any frame could drop it.
        window.frame(&mut picking, 1, |picking| picking.start(asker, &objects));
        picking.keep(asker);
        assert!(picking.pick(objects[1]));
        picking.enter(TEST_WINDOWS[0], 2);
        assert_eq!(picking.take(asker), None);
    }

    /// Review of the eyedropper: the rest of the window lay over what floats, so that a menu
    /// opened from a target lost its presses, and hid the window's shortcuts.
    #[test]
    fn what_floats_over_the_rest_takes_its_presses_and_the_window_s_shortcuts_run() {
        const MENU: WidgetId = WidgetId::new("menu");
        let objects = ids(1);
        let (mut window, mut picking) = (Window::new(), Picking::default());
        picking.enter(TEST_WINDOWS[0], 0);
        let asker = picking.asker(WidgetId::new("row"), objects[0]);
        window.frame(&mut picking, 0, |picking| picking.start(asker, &objects));
        // A menu over the rest, opened from the target, the pointer over it.
        let menu = Rect::from_min_max(Vec2::new(80.0, 20.0), Vec2::new(160.0, 80.0));
        let mut pressed = false;
        let mut menu_frame = |window: &mut Window, picking: &mut Picking| {
            window.frame_with(picking, 0, |ui, picking| {
                picking.keep(asker);
                let response = ui.on_layer(Layer::FLOATING, |ui| ui.interact(MENU, menu));
                pressed = response.pressed;
            });
            pressed
        };
        window.input.pointer_moved(menu.center());
        assert!(!menu_frame(&mut window, &mut picking));
        // Over the rest beside it, the operation's keys first, then the window's.
        let mut chain = Vec::new();
        window
            .state
            .chain_at(Some(Vec2::new(190.0, 50.0)), &mut chain);
        assert_eq!(chain.first(), Some(&OPERATION));
        assert!(chain.contains(&WINDOW_ZONE), "{chain:?}");
        // A press on the menu is the menu's; the session goes on.
        window.input.primary_button(true, menu.center());
        assert!(menu_frame(&mut window, &mut picking));
        assert!(picking.is_picking());
    }

    /// Review of the eyedropper: what was picked for a row waited for it forever, and one
    /// picked in another window was dropped a frame later than one picked in the row's.
    #[test]
    fn a_pick_waits_for_one_frame_of_the_row_s_window() {
        let objects = ids(2);
        let [own, other] = TEST_WINDOWS;
        let mut picking = Picking::default();
        picking.enter(own, 0);
        let asker = picking.asker(WidgetId::new("row"), objects[0]);
        // Picked in the row's window: the frame after reads it, or it goes.
        for taken in [true, false] {
            picking.start(asker, &objects);
            picking.keep(asker);
            assert!(picking.pick(objects[1]));
            picking.end_frame();
            picking.enter(own, 0);
            if taken {
                assert_eq!(picking.take(asker), Some(objects[1]));
            }
            picking.end_frame();
            picking.enter(own, 0);
            assert_eq!(picking.take(asker), None);
        }
        // Picked in another window: the row's next frame reads it, or it goes; frames of the
        // other window leave it.
        picking.start(asker, &objects);
        picking.enter(other, 0);
        assert!(picking.pick(objects[1]));
        picking.end_frame();
        picking.enter(other, 0);
        picking.end_frame();
        picking.enter(own, 0);
        picking.end_frame();
        picking.enter(own, 0);
        assert_eq!(picking.take(asker), None, "dropped after the row's frame");
        picking.start(asker, &objects);
        picking.enter(other, 0);
        assert!(picking.pick(objects[1]));
        picking.end_frame();
        picking.enter(own, 0);
        assert_eq!(picking.take(asker), Some(objects[1]));
    }

    /// Review of the eyedropper: a question over the window ends the session, whose targets
    /// would lie under it, and the window draws again without it.
    #[test]
    fn a_question_ends_the_session_and_the_window_draws_again() {
        let objects = ids(1);
        let (mut window, mut picking) = (Window::new(), Picking::default());
        picking.enter(TEST_WINDOWS[0], 0);
        let asker = picking.asker(WidgetId::new("row"), objects[0]);
        window.frame(&mut picking, 0, |picking| picking.start(asker, &objects));
        window.scene.clear();
        let now = window.input.time();
        let mut ui = Ui::new(
            &mut window.scene,
            &window.styles,
            &window.input,
            &mut window.state,
        );
        picking.give_way(&mut ui);
        drop(ui);
        assert!(!picking.is_picking());
        assert!(window.state.redraw_at().is_some_and(|at| at <= now));
    }

    #[test]
    fn a_session_ends_with_an_object_that_may_stand_for_the_row_that_asked() {
        let objects = ids(3);
        let mut picking = Picking::default();
        picking.enter(WindowId(1), 0);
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
        picking.enter(WindowId(1), 0);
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
        picking.enter(WindowId(2), 0);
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

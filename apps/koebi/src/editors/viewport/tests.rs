//! The viewport's camera, its rulers' numbers, and every gesture through the application's
//! keymap, as a window routes them.

use std::time::Instant;

use koebi_core::input::Modifiers;
use koebi_input::{InputEvent, InputSettings, Keymap};
use koebi_text::Fonts;
use koebi_ui::{Input, Styles, UiState};

use koebi_doc::Mode;

use super::*;
use crate::actions;
use crate::transform::Change;

mod edit_elements;
mod edit_menus;
mod edit_mode;
mod edit_pen;
mod edit_select;
mod extrude;
mod line_mark_paste;
mod line_mark_transforms;
mod line_marks;
mod modules;
mod object_copies;
mod object_keys;
mod picking;
mod redo_panel;
mod resizing;
mod sidebar;
mod sidebar_marks;
mod units;

fn area() -> Rect {
    Rect::from_origin_size(Vec2::new(100.0, 50.0), Vec2::new(400.0, 300.0))
}

/// A4 landscape at the origin.
fn page() -> koebi_geom::Rect {
    koebi_geom::Rect::new(Point::ORIGIN, Point::new(297.0, 210.0))
}

fn camera(center: Point, zoom: f64) -> View {
    View {
        camera: Camera { center, zoom },
        ..View::default()
    }
}

#[track_caller]
fn assert_near(got: f64, want: f64, tolerance: f64) {
    assert!(
        (got - want).abs() <= tolerance,
        "{got} is not within {tolerance} of {want}"
    );
}

#[test]
fn screen_and_document_round_trip_at_every_zoom() {
    let zooms = [1e-6, 1e-4, 1e-2, 1.0, 37.5, 1e3, 1e6, 1e9];
    let centers = [
        Point::ORIGIN,
        Point::new(1.0e5, -2.5e4),
        Point::new(0.3, 0.7),
    ];
    for zoom in zooms {
        for center in centers {
            let view = camera(center, zoom);
            for screen in [
                Vec2::new(117.0, 61.0),
                area().center(),
                Vec2::new(499.5, 349.0),
            ] {
                let document = view.to_document(area(), screen);
                let [x, y] = view.to_screen(area(), document);
                // As exact as f64 holds the document point: a few of its last bits, seen at
                // this zoom; within a billionth of a pixel near the origin.
                let magnitude = document.x.abs().max(document.y.abs());
                let pixels = 1e-9 + 4.0 * f64::EPSILON * magnitude * zoom;
                assert_near(x, f64::from(screen.x), pixels);
                assert_near(y, f64::from(screen.y), pixels);
                // And back to the same document point, to its last bits.
                let back = view.to_document(area(), Vec2::new(screen.x, screen.y));
                assert!((back - document).length() <= 4.0 * f64::EPSILON * magnitude);
            }
        }
    }
}

#[test]
fn the_canvas_image_fills_whole_physical_pixels() {
    let view = camera(Point::new(10.0, 20.0), 2.0);
    let area = Rect::from_origin_size(Vec2::new(10.3, 20.6), Vec2::new(100.2, 50.1));
    let (canvas, snapped) = view.canvas(area, 1.5).expect("a view");
    // From 15.45 to 165.75 physical pixels across: 15 to 166.
    assert_eq!(canvas.extent, Extent::new(151, 75));
    for edge in [snapped.min.x, snapped.min.y, snapped.max.x, snapped.max.y] {
        assert!((edge * 1.5 - (edge * 1.5).round()).abs() < 1e-4, "{edge}");
    }
    assert_near(canvas.zoom, 3.0, 1e-12);
    // The document point at the image's middle is the one the area shows there.
    let middle = view.to_document(area, snapped.center());
    assert!((canvas.center - middle).length() < 1e-5);
    // A document point lands on the image where the area shows it.
    let point = Point::new(12.0, 21.0);
    let [x, y] = canvas.to_target(point);
    let [sx, sy] = view.to_screen(area, point);
    assert_near(x, (sx - f64::from(snapped.min.x)) * 1.5, 1e-6);
    assert_near(y, (sy - f64::from(snapped.min.y)) * 1.5, 1e-6);
    assert!(view.canvas(Rect::ZERO, 1.0).is_none());
}

#[test]
fn rulers_take_their_side() {
    let mut view = View::default();
    let rect = area();
    assert_eq!(
        view.canvas_area(rect, 20.0, 30.0).min,
        rect.min + Vec2::new(30.0, 20.0)
    );
    view.rulers = [false, false, true, true];
    assert_eq!(
        view.canvas_area(rect, 20.0, 30.0).max,
        rect.max - Vec2::new(30.0, 20.0)
    );
}

#[cfg(target_vendor = "apple")]
pub(super) const PRIMARY: Modifiers = Modifiers::LEFT_GUI;
#[cfg(not(target_vendor = "apple"))]
pub(super) const PRIMARY: Modifiers = Modifiers::LEFT_CTRL;

/// The eyedropper's row asking for an object for `node`, in another window than the viewport's.
fn picking_asker(node: koebi_doc::NodeId) -> crate::editors::picking::Asker {
    let window = crate::editors::picking::TEST_WINDOWS[1];
    crate::editors::picking::Asker::in_window(window, WidgetId::new("row"), node)
}

/// A viewport in a window of its own, its input routed through the application's keymap as
/// [`AppWindow::handle`](crate::window::AppWindow::handle) routes it, one frame at a time.
struct Harness {
    design: DesignSystem,
    styles: Styles,
    state: UiState,
    input: Input,
    keymap: Keymap,
    chain: Vec<Context>,
    view: View,
    views: CanvasViews,
    rect: Rect,
    modifiers: Modifiers,
    /// Where the pointer is.
    pointer: Vec2,
    /// The document's generation.
    generation: u64,
    /// The session the viewport shows.
    session: Session,
    /// The programs of the document's pages, for box selections: the session's own, evaluated
    /// each frame, while it is empty.
    pages: Vec<std::sync::Arc<koebi_doc::eval::Program>>,
    /// What evaluates the session's pages.
    evaluator: koebi_doc::eval::Evaluator,
    /// The selection's marks, kept as the window keeps them.
    marks: crate::selection::SelectionMarks,
    /// The preview zone the last frame chose.
    chosen: Option<PreviewZone>,
    /// What the operation a menu chose told, in the last frame that chose one.
    said: Option<crate::operations::Outcome>,
    /// The eyedropper's session, as the window's content keeps it: the viewport picks for it
    /// as the window's editors do.
    picking: Picking,
    /// What the document's module offers: the core's unless a test says otherwise.
    capabilities: Capabilities,
}

impl Harness {
    fn new() -> Self {
        Self::sized(Vec2::new(800.0, 600.0))
    }

    /// A viewport filling a window of `size`.
    fn sized(size: Vec2) -> Self {
        let design = DesignSystem::new(&koebi_tokens::KOEBI).expect("Koebi's schema is valid");
        let mut state = UiState::new();
        state.set_fonts(Fonts::with_embedded());
        let mut harness = Self {
            styles: Styles::resolve(&design),
            design,
            state,
            input: Input::new(),
            keymap: Keymap::new(&actions::GROUPS).expect("the default shortcuts do not conflict"),
            chain: Vec::new(),
            view: View::default(),
            views: CanvasViews::default(),
            rect: Rect::from_origin_size(Vec2::ZERO, size),
            modifiers: Modifiers::NONE,
            pointer: Vec2::ZERO,
            generation: 0,
            session: Session::new(koebi_doc::ops::new_document().unwrap().0),
            pages: Vec::new(),
            evaluator: koebi_doc::eval::Evaluator::new(),
            marks: crate::selection::SelectionMarks::default(),
            chosen: None,
            said: None,
            picking: Picking::default(),
            capabilities: Capabilities::CORE,
        };
        // The first frame frames the page and lays out the zones the keymap reads.
        harness.frame();
        harness
    }

    /// Runs the operations whose actions the keys since the last frame triggered, as the
    /// window does ([`crate::operations::all`]).
    fn operate(&mut self) {
        for operation in crate::operations::all() {
            if self.input.triggered(operation.action()) && operation.poll(&self.session) {
                operation.run(&mut self.session);
            }
        }
    }

    /// The canvas area of the last frame.
    fn area(&self) -> Rect {
        self.view.area
    }

    fn style(&self) -> Style {
        Style::resolve(&self.design)
    }

    fn frame(&mut self) -> koebi_render::Scene {
        let mut scene = koebi_render::Scene::new();
        self.frame_into(&mut scene);
        scene
    }

    /// Draws a frame into `scene`, cleared first.
    fn frame_into(&mut self, scene: &mut koebi_render::Scene) {
        scene.clear();
        self.views.begin_frame();
        self.state.set_window(self.rect);
        let chosen = {
            let pages: &[std::sync::Arc<koebi_doc::eval::Program>] = if self.pages.is_empty() {
                self.evaluator.programs(self.session.document())
            } else {
                &self.pages
            };
            // The selection's marks, as the window works them out.
            let marks = self.marks.of(self.session.document(), pages);
            let active = self.session.document().selection().page();
            let page = crate::document::active_of(pages, active).map(|page| page.bounds());
            let mut ui = Ui::new(scene, &self.styles, &self.input, &mut self.state);
            // The eyedropper's session picks on the canvas, as the window's editors say, its
            // row in another window.
            let window = crate::editors::picking::TEST_WINDOWS[0];
            self.picking.enter(window, self.generation);
            self.picking.target(self.rect);
            let shown = Shown {
                editor: EditorId::from_saved(1),
                page,
                generation: self.generation,
                session: &mut self.session,
                pages,
                marks,
                zone: PreviewZone::FirstPage,
                window: self.rect,
                views: &mut self.views,
                picking: &mut self.picking,
                capabilities: self.capabilities,
            };
            let chosen = show(
                &mut ui,
                WidgetId::new("viewport"),
                self.rect,
                &self.design,
                &mut self.view,
                shown,
            );
            // And over the rest of the window, last, as the window ends its frame.
            crate::editors::picking::elsewhere(&mut ui, self.rect, &mut self.picking);
            chosen
        };
        // As the window does after its frame: the operation chosen runs.
        self.chosen = match chosen {
            Some(Chosen::Zone(zone)) => Some(zone),
            Some(Chosen::Operation(id)) => {
                self.said = crate::operations::run(id, &mut self.session);
                None
            }
            None => None,
        };
        self.input.end_frame();
    }

    /// Feeds `event` to the input and to the keymap, through the contexts at `position`.
    fn send(&mut self, event: InputEvent, position: Vec2) {
        self.state.chain_at(Some(position), &mut self.chain);
        let triggers = self.keymap.handle(
            event,
            &self.chain,
            &InputSettings::default(),
            Instant::now(),
        );
        for triggered in triggers.iter() {
            self.input
                .trigger_by(triggered.action, actions::amount(triggered.gesture.kind));
        }
    }

    fn hold(&mut self, modifiers: Modifiers) {
        self.modifiers = modifiers;
        self.input.set_modifiers(modifiers);
    }

    fn move_to(&mut self, position: Vec2) {
        // As the window feeds it: the position, and the motion that a locked pointer reports
        // alone.
        self.input.pointer_moved_by(position - self.pointer);
        self.pointer = position;
        self.input.pointer_moved(position);
        let modifiers = self.modifiers;
        self.send(
            InputEvent::PointerMove {
                position,
                modifiers,
            },
            position,
        );
    }

    fn wheel(&mut self, delta: Vec2) {
        let position = self.pointer;
        self.input.scrolled(delta);
        let modifiers = self.modifiers;
        self.send(
            InputEvent::Wheel {
                delta,
                position,
                modifiers,
            },
            position,
        );
    }

    fn pinch(&mut self, scale: f32) {
        let position = self.pointer;
        self.send(
            InputEvent::Pinch {
                scale,
                position,
                modifiers: Modifiers::NONE,
            },
            position,
        );
    }

    fn button(&mut self, button: MouseButton, down: bool) {
        let position = self.pointer;
        self.input.mouse_button(button, down);
        if let Some(pointer) = actions::pointer_button(button) {
            self.input.button(pointer, down, position);
        }
        let modifiers = self.modifiers;
        self.send(
            InputEvent::Button {
                button,
                down,
                clicks: 1,
                position,
                modifiers,
            },
            position,
        );
    }

    fn press(&mut self, key: Key) {
        let position = self.pointer;
        let modifiers = self.modifiers;
        for down in [true, false] {
            self.input.key(key, down);
            self.send(
                InputEvent::Key {
                    key,
                    down,
                    repeat: false,
                    modifiers,
                },
                position,
            );
        }
    }

    /// A key going down or up alone: held between the two.
    fn key(&mut self, key: Key, down: bool) {
        let position = self.pointer;
        let modifiers = self.modifiers;
        self.input.key(key, down);
        self.send(
            InputEvent::Key {
                key,
                down,
                repeat: false,
                modifiers,
            },
            position,
        );
    }

    /// The document point under `screen`.
    fn under(&self, screen: Vec2) -> Point {
        self.view.to_document(self.area(), screen)
    }

    /// Draws frames until the camera's move ends.
    fn settle(&mut self) {
        for _ in 0..200 {
            if !self.view.navigation.is_moving() {
                return;
            }
            let next = self.input.time() + Duration::from_millis(16);
            self.input.set_time(next);
            self.frame();
        }
        panic!("the camera never settles");
    }
}

#[test]
fn the_canvas_takes_the_keys_of_the_mode_and_the_rulers_do_not() {
    let mut harness = Harness::new();
    let canvas = harness.area().center();
    let ruler = Vec2::new(harness.area().center().x, harness.area().min.y - 4.0);
    for mode in [Mode::Object, Mode::Edit, Mode::LineMark] {
        harness.session.set_mode(mode).unwrap();
        harness.frame();
        harness.state.chain_at(Some(canvas), &mut harness.chain);
        // The tool in use, when the mode has tools, lies inside the mode.
        let tool = tools::current(&harness.session, harness.capabilities).map(Tool::context);
        let expected: Vec<Context> = tool
            .into_iter()
            .chain([mode_context(mode), VIEWPORT])
            .collect();
        assert_eq!(harness.chain[..expected.len()], expected[..], "{mode:?}");
        harness.state.chain_at(Some(ruler), &mut harness.chain);
        assert_eq!(harness.chain.first(), Some(&VIEWPORT), "{mode:?}");
    }
}

#[test]
fn the_first_frame_fits_the_page() {
    let harness = Harness::new();
    let room = harness.style().pages.room();
    let fitted = View::fitted_pages(harness.area(), page(), room).expect("a camera");
    assert_eq!(harness.view.camera, fitted);
}

#[test]
fn the_wheel_zooms_around_the_pointer_by_the_step_of_its_token() {
    let mut harness = Harness::new();
    let at = Vec2::new(300.0, 200.0);
    harness.move_to(at);
    harness.frame();
    let (before, zoom) = (harness.under(at), harness.view.camera.zoom);
    harness.wheel(Vec2::new(0.0, 1.0));
    harness.frame();
    assert_near(
        harness.view.camera.zoom,
        zoom * harness.style().zoom_step,
        1e-9,
    );
    assert!((harness.under(at) - before).length() < 1e-9);
    // Two notches back out, and a touchpad's many small turns add up in one frame.
    harness.wheel(Vec2::new(0.0, -1.0));
    harness.wheel(Vec2::new(0.0, -0.5));
    harness.wheel(Vec2::new(0.0, -0.5));
    harness.frame();
    assert_near(
        harness.view.camera.zoom,
        zoom / harness.style().zoom_step,
        1e-9,
    );
    assert!((harness.under(at) - before).length() < 1e-9);
}

#[test]
fn a_pinch_zooms_around_the_pointer_by_its_scale() {
    let mut harness = Harness::new();
    let at = Vec2::new(250.0, 300.0);
    harness.move_to(at);
    harness.frame();
    let (before, zoom) = (harness.under(at), harness.view.camera.zoom);
    harness.pinch(1.5);
    harness.pinch(2.0);
    harness.frame();
    assert_near(harness.view.camera.zoom, zoom * 3.0, 1e-6 * zoom);
    harness.pinch(0.5);
    harness.frame();
    assert_near(harness.view.camera.zoom, zoom * 1.5, 1e-6 * zoom);
    assert!((harness.under(at) - before).length() < 1e-6);
}

#[test]
fn ctrl_shift_and_a_sideways_wheel_pan() {
    let mut harness = Harness::new();
    let at = Vec2::new(300.0, 200.0);
    harness.move_to(at);
    harness.frame();
    let step = harness.style().pan_step / harness.view.camera.zoom;
    let start = harness.view.camera.center;
    // Ctrl and the wheel turned up: the view goes left.
    harness.hold(Modifiers::LEFT_CTRL);
    harness.wheel(Vec2::new(0.0, 1.0));
    harness.frame();
    assert!((harness.view.camera.center - (start + Vector::new(-step, 0.0))).length() < 1e-9);
    // Shift and the wheel turned down twice: the view goes down.
    harness.hold(Modifiers::LEFT_SHIFT);
    harness.wheel(Vec2::new(0.0, -2.0));
    harness.frame();
    let moved = start + Vector::new(-step, 2.0 * step);
    assert!((harness.view.camera.center - moved).length() < 1e-9);
    // A sideways wheel, alone: the view follows it.
    harness.hold(Modifiers::NONE);
    harness.wheel(Vec2::new(0.5, 0.0));
    harness.frame();
    let moved = moved + Vector::new(0.5 * step, 0.0);
    assert!((harness.view.camera.center - moved).length() < 1e-9);
    // The zoom never changed.
    let room = harness.style().pages.room();
    let zoom = View::fitted_pages(harness.area(), page(), room)
        .expect("a camera")
        .zoom;
    assert_near(harness.view.camera.zoom, zoom, 1e-12);
}

#[test]
fn the_middle_button_drags_the_canvas_until_it_is_released() {
    let mut harness = Harness::new();
    let at = Vec2::new(300.0, 200.0);
    harness.move_to(at);
    harness.frame();
    let held = harness.under(at);
    harness.button(MouseButton::Middle, true);
    harness.frame();
    for to in [Vec2::new(340.0, 230.0), Vec2::new(420.0, 150.0)] {
        harness.move_to(to);
        harness.frame();
        // The document point under the press stays under the pointer.
        assert!((harness.under(to) - held).length() < 1e-9);
    }
    harness.button(MouseButton::Middle, false);
    harness.frame();
    let camera = harness.view.camera;
    harness.move_to(Vec2::new(200.0, 100.0));
    harness.frame();
    assert_eq!(harness.view.camera, camera);
    assert_eq!(harness.view.navigation.grip(), None);
}

/// Presses the middle button under `modifiers`; where the canvas is then.
fn grab(harness: &mut Harness, modifiers: Modifiers) -> Point {
    harness.hold(modifiers);
    harness.button(MouseButton::Middle, true);
    harness.frame();
    harness.view.camera.center
}

/// Moves the pointer by `by`, which brings the canvas `expected` pixels from `start`.
#[track_caller]
fn assert_pans(harness: &mut Harness, start: Point, by: Vec2, expected: Vector) {
    harness.move_to(harness.pointer + by);
    harness.frame();
    let camera = harness.view.camera;
    let panned = (start - camera.center) * camera.zoom;
    assert!((panned - expected).length() < 1e-4, "{panned:?}");
}

/// #475: Shift or Ctrl still held after a precise or snapped move, the middle button pans.
#[test]
fn a_pan_ignores_the_modifiers_held_before_it() {
    let mut harness = Harness::new();
    harness.move_to(Vec2::new(300.0, 200.0));
    harness.frame();
    let held = Modifiers::LEFT_SHIFT.union(Modifiers::LEFT_CTRL);
    let start = grab(&mut harness, held);
    let (by, all) = (Vec2::new(40.0, 30.0), Vector::new(40.0, 30.0));
    assert_pans(&mut harness, start, by, all);
    // Released and pressed again, each counts.
    harness.hold(Modifiers::NONE);
    harness.frame();
    harness.hold(Modifiers::LEFT_SHIFT);
    assert_pans(&mut harness, start, by, all * 1.1);
    harness.hold(Modifiers::LEFT_CTRL);
    let zoom = harness.view.camera.zoom;
    let step = grid_spacing(&harness.style().dots, zoom).expect("a grid") * zoom;
    let nearest = |pixels: f64| (pixels / step).round() * step;
    let stepped = Vector::new(nearest(44.0), nearest(33.0));
    assert!((stepped - all * 1.1).length() > 1.0, "a point off the grid");
    assert_pans(&mut harness, start, Vec2::ZERO, stepped);
}

#[test]
fn shift_slows_a_pan_and_ctrl_moves_it_by_steps_of_the_grid() {
    let mut harness = Harness::new();
    harness.move_to(Vec2::new(300.0, 200.0));
    harness.frame();
    let zoom = harness.view.camera.zoom;
    let step = grid_spacing(&harness.style().dots, zoom).expect("a grid") * zoom;
    #[allow(clippy::cast_possible_truncation, reason = "a few pixels")]
    let pixels = step as f32;
    // Shift, pressed before the pointer moves: a tenth of the motion.
    let start = grab(&mut harness, Modifiers::NONE);
    harness.hold(Modifiers::LEFT_SHIFT);
    let by = Vec2::new(10.0 * pixels, 0.0);
    assert_pans(&mut harness, start, by, Vector::new(step, 0.0));
    // Ctrl: the whole steps nearest to where the pointer is, 1.4 and 2.6 steps away.
    harness.hold(Modifiers::LEFT_CTRL);
    let by = Vec2::new(0.4 * pixels, 2.6 * pixels);
    assert_pans(&mut harness, start, by, Vector::new(step, 3.0 * step));
    // Less than half a step more changes nothing.
    let by = Vec2::new(0.0, 0.2 * pixels);
    assert_pans(&mut harness, start, by, Vector::new(step, 3.0 * step));
    // Released, the canvas is where the pointer brings it.
    harness.hold(Modifiers::NONE);
    let all = Vector::new(1.4 * step, 2.8 * step);
    assert_pans(&mut harness, start, Vec2::ZERO, all);
}

#[test]
fn a_pan_carried_past_the_edge_keeps_going_and_ends_with_one_warp() {
    let mut harness = Harness::new();
    let area = harness.area();
    let at = area.center();
    harness.move_to(at);
    harness.frame();
    let held = harness.under(at);
    harness.button(MouseButton::Middle, true);
    harness.frame();
    // Locked, the pointer reports motion alone: one canvas width and a half to the right.
    let total = area.width() * 1.5;
    for _ in 0..6 {
        harness.input.pointer_moved_by(Vec2::new(total / 6.0, 0.0));
        harness.frame();
        assert!(harness.state.pointer_lock().is_some());
    }
    // The canvas followed the whole motion: the point held is under the virtual cursor.
    let gone = at + Vec2::new(total, 0.0);
    // (Motion adds up in f32 logical pixels.)
    assert!((harness.under(gone) - held).length() < 1e-3);
    // The pointer will come back where the cursor is drawn, folded into the canvas.
    let back = harness.state.pointer_lock().expect("locked");
    let folded = koebi_ui::fold(gone, area);
    assert!((back - folded).length() < 1e-3, "{back:?} {folded:?}");
    assert!(area.contains(back));
    harness.button(MouseButton::Middle, false);
    harness.frame();
    assert_eq!(harness.state.pointer_lock(), None);
    assert_eq!(harness.view.navigation.grip(), None);
}

#[test]
fn the_keypad_zooms_on_the_middle_and_pans() {
    let mut harness = Harness::new();
    harness.move_to(Vec2::new(250.0, 120.0));
    harness.frame();
    let middle = harness.area().center();
    let (before, zoom) = (harness.under(middle), harness.view.camera.zoom);
    harness.press(Key::KeypadPlus);
    harness.frame();
    assert_near(
        harness.view.camera.zoom,
        zoom * harness.style().zoom_step,
        1e-9,
    );
    assert!((harness.under(middle) - before).length() < 1e-9);
    harness.press(Key::KeypadMinus);
    harness.frame();
    assert_near(harness.view.camera.zoom, zoom, 1e-9);
    let start = harness.view.camera.center;
    harness.hold(Modifiers::LEFT_CTRL);
    harness.press(Key::Keypad8);
    harness.frame();
    let step = harness.style().pan_step / zoom;
    assert!((harness.view.camera.center - (start + Vector::new(0.0, -step))).length() < 1e-9);
    harness.hold(Modifiers::NONE);
    harness.press(Key::Keypad1);
    harness.frame();
    assert_near(harness.view.camera.zoom, ACTUAL, 1e-12);
}

#[test]
fn framing_moves_the_camera_in_an_eased_motion() {
    let mut harness = Harness::new();
    let fitted = harness.view.camera;
    harness.move_to(Vec2::new(300.0, 200.0));
    harness.wheel(Vec2::new(0.0, 4.0));
    harness.frame();
    assert_ne!(harness.view.camera, fitted);
    // Shift C: Fit Document, eased from where the camera is.
    harness.hold(Modifiers::LEFT_SHIFT);
    harness.press(Key::C);
    harness.frame();
    assert!(harness.view.navigation.is_moving());
    harness.settle();
    assert_eq!(harness.view.camera, fitted);
    // Ctrl (Command) and the keypad's 0: Reset View, the page centered at its real size.
    harness.hold(PRIMARY);
    harness.press(Key::Keypad0);
    harness.frame();
    harness.settle();
    assert_eq!(harness.view.camera.center, page().center());
    assert_near(harness.view.camera.zoom, ACTUAL, 1e-12);
    // The keypad's period: Frame Selected, the document without a selection.
    harness.hold(Modifiers::NONE);
    harness.press(Key::KeypadPeriod);
    harness.frame();
    harness.settle();
    assert_eq!(harness.view.camera, fitted);
}

#[test]
fn overlays_toggle_from_their_actions() {
    let mut harness = Harness::new();
    harness.move_to(Vec2::new(300.0, 200.0));
    harness.frame();
    harness.hold(PRIMARY);
    harness.press(Key::R);
    harness.frame();
    assert_eq!(harness.view.rulers, [false; 4]);
    harness.press(Key::R);
    harness.frame();
    assert_eq!(harness.view.rulers, [true, true, false, false]);
    harness.input.trigger(&TOGGLE_GRID);
    harness.frame();
    assert!(!harness.view.overlays.grid);
}

#[test]
fn a_viewport_asks_for_its_view_of_the_document() {
    let mut harness = Harness::new();
    assert!(harness.views.any_wanted());
    let area = harness.area();
    let (wanted, _) = harness.view.canvas(area, 1.0).expect("a view");
    let editor = EditorId::from_saved(1);
    harness.views.begin_frame();
    assert_eq!(harness.views.show(editor, wanted), None);
    harness.frame();
    assert!(harness.views.any_wanted());
}

/// The viewport's frames rendered offscreen as a window renders them: the canvas draws the
/// views the frame asked for into their targets, then the frame shows them.
struct Offscreen<'a> {
    gpu: &'a koebi_testkit::HeadlessGpu,
    canvas: koebi_canvas::Canvas,
    renderer: koebi_render::Renderer2D,
    targets: crate::canvas::CanvasTargets,
    pages: Vec<std::sync::Arc<koebi_doc::eval::Program>>,
}

impl<'a> Offscreen<'a> {
    const FORMAT: koebi_gpu::TextureFormat = koebi_gpu::TextureFormat::Rgba8Unorm;

    fn new(gpu: &'a koebi_testkit::HeadlessGpu) -> Self {
        let mut renderer =
            koebi_render::Renderer2D::new(&gpu.device, Self::FORMAT).expect("a renderer");
        renderer.set_fonts(Fonts::with_embedded());
        renderer
            .set_icons(koebi_icons::packed())
            .expect("a valid icon set");
        Self {
            gpu,
            canvas: koebi_canvas::Canvas::new(&gpu.device).expect("a canvas"),
            renderer,
            targets: crate::canvas::CanvasTargets::new(),
            pages: crate::document::DocumentState::new().pages().to_vec(),
        }
    }

    /// Draws a frame of `harness` and renders it; returns the image, whether a view got its
    /// first image, and how many allocations drawing the views made.
    fn render(&mut self, harness: &mut Harness) -> (koebi_testkit::Image, bool, u64) {
        let mut scene = harness.frame();
        scene.set_clear_color(harness.style().canvas);
        let Self {
            gpu,
            canvas,
            renderer,
            targets,
            pages,
        } = self;
        let (mut appeared, mut allocations) = (false, 0);
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the window's size in pixels"
        )]
        let extent = Extent::new(harness.rect.width() as u32, harness.rect.height() as u32);
        let image = gpu
            .render_offscreen(extent, Self::FORMAT, |encoder, target| {
                let (count, drawn) = koebi_testkit::allocations(|| {
                    targets.render(
                        &gpu.device,
                        encoder,
                        canvas,
                        renderer,
                        &mut harness.views,
                        pages,
                    )
                });
                appeared = drawn.expect("the views drawn");
                allocations = count;
                renderer
                    .render(encoder, target, &scene, 0, 1.0)
                    .expect("the frame rendered");
            })
            .expect("offscreen rendering");
        (image, appeared, allocations)
    }

    /// The image of `harness` once its views show.
    fn settled(&mut self, harness: &mut Harness) -> koebi_testkit::Image {
        self.render(harness);
        let (image, again, _) = self.render(harness);
        assert!(
            !again,
            "a view shows from the frame after its image appears"
        );
        image
    }
}

#[track_caller]
fn assert_golden(image: &koebi_testkit::Image, name: &str) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    koebi_testkit::assert_golden_at(
        &root.join("tests").join("golden"),
        &std::env::temp_dir().join("koebi-golden-failures"),
        name,
        image,
        koebi_testkit::Tolerance::new(3, 8),
    );
}

#[test]
fn the_default_document_matches_golden_at_several_zooms() {
    let Some(gpu) =
        koebi_testkit::gpu_or_skip("the_default_document_matches_golden_at_several_zooms")
    else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let mut harness = Harness::sized(Vec2::new(480.0, 320.0));
    // The first frame asks for the view; its image shows from the next.
    let (_, appeared, _) = offscreen.render(&mut harness);
    assert!(appeared);
    let (fitted, appeared, _) = offscreen.render(&mut harness);
    assert!(!appeared);
    assert_golden(&fitted, "viewport_fit");
    // A view that did not change draws nothing again, and allocates nothing.
    let (_, _, allocations) = offscreen.render(&mut harness);
    assert_eq!(allocations, 0);
    // The page at its real size, centered: wider than the view.
    harness.move_to(Vec2::new(240.0, 160.0));
    harness.hold(PRIMARY);
    harness.press(Key::Keypad0);
    harness.frame();
    harness.settle();
    harness.hold(Modifiers::NONE);
    assert_golden(&offscreen.settled(&mut harness), "viewport_actual");
    // Close on the page's top left corner, its edge on whole pixels.
    harness.press(Key::Home);
    harness.frame();
    harness.settle();
    let corner = harness.view.to_screen_f32(harness.area(), Point::ORIGIN);
    harness.move_to(corner + Vec2::new(0.5, 0.5));
    harness.wheel(Vec2::new(0.0, 16.0));
    assert_golden(&offscreen.settled(&mut harness), "viewport_corner");
    // Far out: the page small among the dots.
    harness.wheel(Vec2::new(0.0, -30.0));
    assert_golden(&offscreen.settled(&mut harness), "viewport_far");
    // The zone tool over the page, fitted: the shade outside, the edge and its handles.
    harness.press(Key::Home);
    harness.frame();
    harness.settle();
    let zone = koebi_geom::Rect::new(Point::new(59.4, 42.0), Point::new(237.6, 168.0));
    harness.view.zone.start_for_tests(zone);
    assert_golden(&offscreen.settled(&mut harness), "viewport_zone");
    harness.press(Key::Escape);
    harness.frame();
    // A window resized: the same image shows the view at its new size, in the part of its
    // texture the view covers.
    let editor = EditorId::from_saved(1);
    let shown = |harness: &mut Harness| {
        let (view, _) = harness.view.canvas(harness.area(), 1.0).expect("a view");
        harness
            .views
            .show(editor, view)
            .map(|shown| (shown, view.extent))
    };
    let ((before, _), first) = shown(&mut harness).expect("an image");
    harness.rect = Rect::from_origin_size(Vec2::ZERO, Vec2::new(360.0, 240.0));
    let (_, appeared, _) = offscreen.render(&mut harness);
    assert!(!appeared);
    let ((image, part), extent) = shown(&mut harness).expect("an image");
    assert_eq!(image, before);
    let capacity = koebi_canvas::ViewTarget::capacity_for(first, extent);
    let [width, height] = koebi_canvas::ViewTarget::part(capacity, extent);
    assert_eq!(part.max, Vec2::new(width, height));
    assert!(
        width < 1.0,
        "a texture with room to spare: {capacity:?} for {extent:?}"
    );
    // A view no viewport asks for gives back its target and its image.
    assert_eq!(offscreen.renderer.image_count(), 1);
    harness.views.begin_frame();
    let Offscreen {
        canvas,
        renderer,
        targets,
        pages,
        ..
    } = &mut offscreen;
    gpu.render_offscreen(Extent::new(8, 8), Offscreen::FORMAT, |encoder, _| {
        targets
            .render(
                &gpu.device,
                encoder,
                canvas,
                renderer,
                &mut harness.views,
                pages,
            )
            .expect("nothing drawn");
    })
    .expect("offscreen rendering");
    assert_eq!(renderer.image_count(), 0);
    gpu.assert_no_validation_errors();
}

#[test]
fn steady_frames_of_a_viewport_allocate_nothing() {
    let mut harness = Harness::new();
    let mut scene = koebi_render::Scene::new();
    let mut failures = Vec::new();
    let mut check = |harness: &mut Harness, what: &str| {
        for _ in 0..5 {
            harness.frame_into(&mut scene);
        }
        let (count, ()) = koebi_testkit::allocations(|| harness.frame_into(&mut scene));
        if count > 0 {
            failures.push(format!("{what}: {count}"));
        }
    };
    check(&mut harness, "still");
    harness.move_to(Vec2::new(300.0, 200.0));
    check(&mut harness, "the pointer over the canvas");
    harness.move_to(Vec2::new(300.0, 6.0));
    check(&mut harness, "the pointer over a ruler");
    harness.move_to(Vec2::new(300.0, 200.0));
    harness.wheel(Vec2::new(0.0, 12.0));
    check(&mut harness, "zoomed in, the rulers in decimals");
    harness.button(MouseButton::Middle, true);
    check(&mut harness, "holding the canvas");
    harness.move_to(Vec2::new(320.0, 210.0));
    check(&mut harness, "dragged");
    harness.button(MouseButton::Middle, false);
    harness.hold(Modifiers::LEFT_SHIFT);
    harness.press(Key::C);
    check(&mut harness, "framing");
    // With a selection: its marks, the palette, the Select tool over the canvas.
    let (mut document, page) = koebi_doc::ops::new_document().unwrap();
    let rectangle = koebi_doc::ops::add_shape(
        &mut document,
        page.stack,
        koebi_doc::ops::Shape::Rectangle(Vector::new(40.0, 30.0)),
    )
    .unwrap();
    let mut selection = koebi_doc::Selection::default();
    selection.select(rectangle);
    document.select(selection, "Select");
    harness.session = Session::new(document);
    let mut evaluator = koebi_doc::eval::Evaluator::new();
    harness.pages = vec![std::sync::Arc::clone(
        &evaluator.programs(harness.session.document())[0],
    )];
    harness.hold(Modifiers::NONE);
    harness.move_to(Vec2::new(300.0, 200.0));
    check(&mut harness, "a selection");
    // The sidebar open on the Item tab, the pointer over its fields, then over the canvas.
    harness.press(Key::N);
    harness.frame();
    let later = harness.input.time() + Duration::from_secs(1);
    harness.input.set_time(later);
    harness.frame();
    let panel = harness.view.sidebar.covered().panel;
    assert!(panel.width() > 100.0, "the sidebar opened: {panel:?}");
    harness.move_to(Vec2::new(panel.center().x, panel.min.y + 30.0));
    check(&mut harness, "the sidebar's Item tab");
    // Its rotation locked, the pointer on the location's padlock, its hint shown.
    let locks = koebi_doc::transforms::Locks {
        rotation: true,
        ..koebi_doc::transforms::Locks::default()
    };
    harness
        .session
        .run("Lock", |document| {
            koebi_doc::ops::set_locks(document, rectangle, locks)
        })
        .unwrap();
    let (sidebar, group) = (harness.styles.sidebar, harness.styles.property_group);
    let padlock = Vec2::new(
        panel.max.x - sidebar.tab_width - sidebar.padding - group.decorator_width * 0.5,
        panel.min.y + sidebar.padding + group.row_height + group.row_gap * 0.5,
    );
    harness.move_to(padlock);
    let mut probe = koebi_render::Scene::new();
    harness.frame_into(&mut probe);
    let without = probe.glyph_count();
    let later = harness.input.time() + Duration::from_secs(2);
    harness.input.set_time(later);
    harness.frame_into(&mut probe);
    assert!(probe.glyph_count() > without, "the padlock's hint shows");
    check(&mut harness, "a padlock's hint, a group locked");
    harness.move_to(Vec2::new(300.0, 200.0));
    check(&mut harness, "the canvas beside the sidebar");
    harness.press(Key::N);
    harness.frame();
    let later = harness.input.time() + Duration::from_secs(1);
    harness.input.set_time(later);
    // After a transform, its redo panel.
    harness.press(Key::G);
    harness.frame();
    harness.input.typed("10");
    harness.frame();
    harness.press(Key::Enter);
    harness.frame();
    assert!(harness.view.redo.last().is_some());
    check(&mut harness, "the redo panel");
    // The 2D cursor, then the snap pie open over the canvas.
    cursor_2d::place(&mut harness.session, Point::new(60.0, 40.0));
    check(&mut harness, "the 2D cursor");
    harness.hold(Modifiers::LEFT_SHIFT);
    harness.press(Key::S);
    harness.frame();
    harness.hold(Modifiers::NONE);
    harness.move_to(Vec2::new(360.0, 200.0));
    assert!(harness.view.pie.is_open());
    check(&mut harness, "the snap pie");
    harness.press(Key::Escape);
    harness.frame();
    // Two pages, a name under the pointer, then the Page menu open.
    harness
        .session
        .run("New Page", koebi_doc::ops::add_page)
        .unwrap();
    harness.pages.clear();
    harness.frame();
    let page = koebi_doc::ops::pages(harness.session.document())
        .next()
        .unwrap();
    let name = harness.view.pages.name(page).expect("a name");
    harness.move_to(name.center());
    check(&mut harness, "a page's name under the pointer");
    harness.button(MouseButton::Right, true);
    harness.frame();
    harness.button(MouseButton::Right, false);
    assert!(harness.view.pages.is_menu_open());
    check(&mut harness, "the Page menu");
    harness.press(Key::Escape);
    harness.frame();
    // The Shape tool: its pointer over the canvas, its menu of variants, a shape held still
    // while it is drawn.
    tools::choose(&mut harness.session, &tools::shape::SHAPE_TOOL);
    harness.move_to(Vec2::new(300.0, 200.0));
    check(&mut harness, "the Shape tool over the canvas");
    let style = harness.style().palette;
    let (_, button) = palette::buttons(harness.area(), (Mode::Object, harness.capabilities), style)
        .nth(2)
        .expect("the Shape tool's button");
    click_at(&mut harness, button.center(), MouseButton::Right);
    assert!(harness.view.palette.is_menu_open());
    check(&mut harness, "the palette's menu of variants");
    harness.press(Key::Escape);
    harness.frame();
    drag_to(
        &mut harness,
        Vec2::new(300.0, 200.0),
        Vec2::new(360.0, 240.0),
        2,
    );
    check(&mut harness, "a shape held still while it is drawn");
    harness.button(MouseButton::Left, false);
    harness.frame();
    // The Add menu, then the Object menu, open over the canvas.
    harness.hold(Modifiers::LEFT_SHIFT);
    harness.press(Key::A);
    harness.frame();
    harness.hold(Modifiers::NONE);
    assert!(harness.view.adding.is_open());
    check(&mut harness, "the Add menu");
    harness.press(Key::Escape);
    harness.frame();
    click_at(&mut harness, Vec2::new(300.0, 200.0), MouseButton::Right);
    assert!(harness.view.context.is_open());
    check(&mut harness, "the context menu");
    harness.press(Key::Escape);
    harness.frame();
    // The Curve tool: a curve being drawn, the pointer still between clicks, then a handle
    // pulled and held still, then a NURBS path's band.
    tools::choose(&mut harness.session, &tools::curve::CURVE_TOOL);
    click_at(&mut harness, Vec2::new(260.0, 220.0), MouseButton::Left);
    click_at(&mut harness, Vec2::new(320.0, 180.0), MouseButton::Left);
    harness.move_to(Vec2::new(360.0, 240.0));
    check(&mut harness, "a curve drawn, the pointer still");
    drag_to(
        &mut harness,
        Vec2::new(380.0, 220.0),
        Vec2::new(400.0, 260.0),
        2,
    );
    check(&mut harness, "a handle pulled, held still");
    harness.button(MouseButton::Left, false);
    harness.frame();
    harness.press(Key::Escape);
    harness.frame();
    tools::choose_variant(&mut harness.session, &tools::curve::CURVE_TOOL, 2);
    click_at(&mut harness, Vec2::new(260.0, 220.0), MouseButton::Left);
    click_at(&mut harness, Vec2::new(320.0, 180.0), MouseButton::Left);
    harness.move_to(Vec2::new(360.0, 240.0));
    check(&mut harness, "a NURBS path drawn, the pointer still");
    harness.press(Key::Escape);
    harness.frame();
    // A curve drawn by hand, held still; then a free shape between clicks.
    tools::choose_variant(
        &mut harness.session,
        &tools::curve::CURVE_TOOL,
        tools::curve::FREE,
    );
    drag_to(
        &mut harness,
        Vec2::new(260.0, 220.0),
        Vec2::new(360.0, 180.0),
        4,
    );
    check(&mut harness, "a curve drawn by hand, held still");
    harness.press(Key::Escape);
    harness.frame();
    harness.button(MouseButton::Left, false);
    harness.frame();
    tools::choose_variant(
        &mut harness.session,
        &tools::shape::SHAPE_TOOL,
        tools::shape::FREE,
    );
    click_at(&mut harness, Vec2::new(260.0, 220.0), MouseButton::Left);
    click_at(&mut harness, Vec2::new(320.0, 180.0), MouseButton::Left);
    harness.move_to(Vec2::new(360.0, 240.0));
    check(&mut harness, "a free shape drawn, the pointer still");
    harness.press(Key::Escape);
    harness.frame();
    // The pen aiming with Shift at the rectangle's right side, then tracing along it; the view
    // framing the pages first.
    tools::choose_variant(&mut harness.session, &tools::curve::CURVE_TOOL, 0);
    harness.move_to(harness.area().center());
    harness.press(Key::Home);
    harness.frame();
    harness.settle();
    harness.frame();
    harness.hold(Modifiers::LEFT_SHIFT);
    let program = std::sync::Arc::clone(&harness.evaluator.programs(harness.session.document())[0]);
    let bounds = drawn_bounds(&program, rectangle);
    let side =
        (harness.view).to_screen_f32(harness.area(), Point::new(bounds.max.x, bounds.center().y));
    harness.move_to(side + Vec2::new(4.0, 0.0));
    harness.frame();
    assert!(harness.view.tools.aimed.is_some());
    check(&mut harness, "the pen aiming at a curve");
    click_at(&mut harness, side + Vec2::new(4.0, 0.0), MouseButton::Left);
    harness.move_to(side + Vec2::new(30.0, 60.0));
    assert!(matches!(harness.view.tools.drag, Some(tools::Drag::Pen(_))));
    check(
        &mut harness,
        "a curve traced along another, the pointer still",
    );
    harness.press(Key::Escape);
    harness.frame();
    harness.hold(Modifiers::NONE);
    // The eyedropper's session, the pointer over the canvas.
    let asker = picking_asker(rectangle);
    harness.picking.start(asker, &[rectangle]);
    harness.move_to(harness.area().center());
    check(&mut harness, "picking for the eyedropper");
    harness.picking.cancel();
    assert!(
        failures.is_empty(),
        "allocations in steady frames: {failures:#?}"
    );
    // The canvas, its grid and its rulers were drawn.
    assert!(scene.rect_count() > 10 && scene.glyph_count() > 10);
}

#[test]
fn a_click_on_the_rulers_corner_cycles_their_units() {
    let mut harness = Harness::new();
    let corner = Rect::from_min_max(harness.rect.min, harness.area().min);
    harness.move_to(corner.center());
    harness.frame();
    for want in [
        Units::Metric,
        Units::Imperial,
        Units::Typographic,
        Units::Pixel,
        Units::Document,
    ] {
        harness.button(MouseButton::Left, true);
        harness.frame();
        harness.button(MouseButton::Left, false);
        harness.frame();
        assert_eq!(harness.view.units, want);
    }
}

#[test]
fn two_fingers_drag_and_spread_the_canvas() {
    let mut harness = Harness::new();
    let (a, b) = (Vec2::new(300.0, 300.0), Vec2::new(400.0, 300.0));
    harness.input.touched(1, a);
    harness.input.touched(2, b);
    harness.frame();
    let held = harness.under(Vec2::new(350.0, 300.0));
    let zoom = harness.view.camera.zoom;
    // Both fingers move: the point under their middle follows it.
    let by = Vec2::new(30.0, -20.0);
    harness.input.finger_moved(1, a + by);
    harness.input.finger_moved(2, b + by);
    harness.frame();
    let middle = Vec2::new(380.0, 280.0);
    assert!((harness.under(middle) - held).length() < 1e-9);
    assert_near(harness.view.camera.zoom, zoom, 1e-12);
    // They spread to twice their distance around the same middle: twice the zoom there.
    harness.input.finger_moved(1, Vec2::new(280.0, 280.0));
    harness.input.finger_moved(2, Vec2::new(480.0, 280.0));
    harness.frame();
    assert_near(harness.view.camera.zoom, 2.0 * zoom, 1e-6 * zoom);
    assert!((harness.under(middle) - held).length() < 1e-6);
    // A system pinch zooms through the keymap instead: the spread no longer does.
    harness.input.system_pinched();
    harness.input.finger_moved(2, Vec2::new(580.0, 280.0));
    harness.frame();
    assert!(harness.view.camera.zoom < 2.0 * zoom * (1.0 + 1e-6));
    harness.input.lifted(1);
    harness.input.lifted(2);
    harness.frame();
    assert_eq!(harness.input.touch_count(), 0);
}

#[test]
fn another_document_is_framed_anew() {
    let mut harness = Harness::new();
    let fitted = harness.view.camera;
    harness.move_to(Vec2::new(300.0, 200.0));
    harness.wheel(Vec2::new(0.0, 5.0));
    harness.frame();
    assert_ne!(harness.view.camera, fitted);
    // The same document: the camera stays.
    harness.frame();
    assert_ne!(harness.view.camera, fitted);
    // Another one: framed again.
    harness.generation += 1;
    harness.frame();
    assert_eq!(harness.view.camera, fitted);
}

#[test]
fn the_zone_tool_resizes_moves_and_keeps_the_preview_zone() {
    let mut harness = Harness::new();
    let start = koebi_geom::Rect::new(Point::new(60.0, 40.0), Point::new(240.0, 170.0));
    harness.view.zone.start_for_tests(start);
    harness.frame();
    let zoom = harness.view.camera.zoom;
    // The bottom right handle, dragged 40 and 20 pixels.
    let corner = harness.view.to_screen_f32(harness.area(), start.max);
    harness.move_to(corner);
    harness.frame();
    harness.button(MouseButton::Left, true);
    harness.frame();
    harness.move_to(corner + Vec2::new(40.0, 20.0));
    harness.frame();
    harness.button(MouseButton::Left, false);
    harness.frame();
    let resized = harness.view.zone.edited().expect("still editing");
    assert_eq!(resized.min, start.min);
    assert_near(resized.max.x, start.max.x + 40.0 / zoom, 1e-6);
    assert_near(resized.max.y, start.max.y + 20.0 / zoom, 1e-6);
    // Its inside moves it whole.
    let inside = harness.view.to_screen_f32(harness.area(), resized.center());
    harness.move_to(inside);
    harness.frame();
    harness.button(MouseButton::Left, true);
    harness.frame();
    harness.move_to(inside - Vec2::new(10.0, 0.0));
    harness.frame();
    harness.button(MouseButton::Left, false);
    harness.frame();
    let moved = harness.view.zone.edited().expect("still editing");
    assert_near(moved.width(), resized.width(), 1e-9);
    assert_near(moved.min.x, resized.min.x - 10.0 / zoom, 1e-6);
    // The canvas did not move meanwhile.
    assert_near(harness.view.camera.zoom, zoom, 1e-12);
    // Enter keeps it.
    harness.press(Key::Enter);
    harness.frame();
    assert_eq!(harness.chosen, Some(PreviewZone::Rect(moved)));
    assert!(!harness.view.zone.is_editing());
}

#[test]
fn escape_leaves_the_preview_zone_as_it_was() {
    let mut harness = Harness::new();
    let start = koebi_geom::Rect::new(Point::new(10.0, 10.0), Point::new(50.0, 40.0));
    harness.view.zone.start_for_tests(start);
    harness.move_to(Vec2::new(300.0, 200.0));
    harness.frame();
    harness.press(Key::Escape);
    harness.frame();
    assert_eq!(harness.chosen, None);
    assert!(!harness.view.zone.is_editing());
}

/// Goes through the open menu `state` reads along `path`: down to each item, Right into each
/// submenu, then Enter on the last item; a frame each.
fn choose_in(harness: &mut Harness, state: fn(&View) -> Option<usize>, path: &[usize]) {
    for (depth, &item) in path.iter().enumerate() {
        for _ in 0..16 {
            if state(&harness.view) == Some(item) {
                break;
            }
            harness.press(Key::Down);
            harness.frame();
        }
        assert_eq!(state(&harness.view), Some(item), "at depth {depth}");
        let key = if depth + 1 == path.len() {
            Key::Enter
        } else {
            Key::Right
        };
        harness.press(key);
        harness.frame();
    }
}

/// A right click at `at` on the canvas, then the context menu's item at `path`.
fn context_menu(harness: &mut Harness, at: Vec2, path: &[usize]) {
    click_at(harness, at, MouseButton::Right);
    assert!(harness.view.context.is_open());
    choose_in(harness, |view| view.context.highlighted(), path);
    assert!(!harness.view.context.is_open());
}

#[test]
fn the_canvas_context_menu_defines_the_preview() {
    let mut harness = Harness::new();
    // Nothing selected: the Viewport menu; Define Preview ▸ Whole Page, at once.
    context_menu(&mut harness, Vec2::new(300.0, 200.0), &[9, 0]);
    assert_eq!(harness.chosen, Some(PreviewZone::FirstPage));
    // A right click on a ruler opens nothing: the menu is the canvas's.
    harness.move_to(Vec2::new(300.0, 6.0));
    harness.frame();
    harness.button(MouseButton::Right, true);
    harness.frame();
    assert!(!harness.view.context.is_open());
    harness.button(MouseButton::Right, false);
    harness.frame();
    // Zone… starts the zone tool.
    context_menu(&mut harness, Vec2::new(300.0, 200.0), &[9, 1]);
    assert!(harness.view.zone.is_editing());
    harness.press(Key::Escape);
    harness.frame();
}

#[test]
fn the_add_menu_adds_shapes_and_curves_at_the_2d_cursor() {
    let mut harness = Harness::new();
    cursor_2d::place(&mut harness.session, Point::new(60.0, 40.0));
    harness.move_to(harness.area().center());
    harness.frame();
    // Shift+A opens the menu where the pointer is: the shapes, then the curves.
    harness.hold(Modifiers::LEFT_SHIFT);
    harness.press(Key::A);
    harness.frame();
    harness.hold(Modifiers::NONE);
    assert!(harness.view.adding.is_open());
    choose_in(&mut harness, |view| view.adding.highlighted(), &[7]);
    assert!(!harness.view.adding.is_open());
    // A Bézier circle on the cursor, stroked and not filled, selected alone, one step.
    let objects = path_objects(&harness);
    assert_eq!(objects.len(), 1);
    let object = objects[0];
    assert_eq!(local_of(&harness, object).location, Vector::new(60.0, 40.0));
    let document = harness.session.document();
    let style = koebi_doc::ops::style_of(document, object).unwrap();
    assert_eq!(style.fill, None);
    assert_eq!(
        style.stroke,
        koebi_doc::session::DefaultStyle::default().stroke
    );
    assert_eq!(document.selection().objects(), [object]);
    assert_eq!(
        document.undo_labels().collect::<Vec<_>>(),
        ["Add Bézier circle"]
    );
    // Over the palette, Shift+A opens nothing.
    let palette = palette::rect(
        harness.area(),
        (Mode::Object, harness.capabilities),
        harness.style().palette,
    );
    harness.move_to(palette.center());
    harness.frame();
    harness.hold(Modifiers::LEFT_SHIFT);
    harness.press(Key::A);
    harness.frame();
    harness.hold(Modifiers::NONE);
    assert!(!harness.view.adding.is_open());
}

#[test]
fn the_context_menu_adds_selects_moves_the_cursor_and_deletes() {
    let mut harness = Harness::new();
    let at = harness.area().center();
    // Nothing selected, the Viewport menu: Add ▸ Rectangle, on the page's middle as the cursor
    // was never placed.
    context_menu(&mut harness, at, &[1, 1]);
    let objects = path_objects(&harness);
    assert_eq!(objects.len(), 1);
    let rectangle = objects[0];
    assert_eq!(
        local_of(&harness, rectangle).location,
        Vector::new(148.5, 105.0)
    );
    assert_eq!(harness.session.selection().objects(), [rectangle]);
    // Something selected, the Object menu: Deselect All.
    context_menu(&mut harness, at, &[4]);
    assert!(harness.session.selection().is_empty());
    // The Viewport menu again: Select All.
    context_menu(&mut harness, at, &[3]);
    assert_eq!(harness.session.selection().objects(), [rectangle]);
    // The Object menu: Cursor to Selected, then Delete.
    context_menu(&mut harness, at, &[23]);
    let cursor = harness.session.context().cursor;
    assert!(cursor.placed);
    assert!(same_point(cursor.position, Point::new(148.5, 105.0)));
    context_menu(&mut harness, at, &[20]);
    assert_eq!(path_objects(&harness).len(), 0);
    assert_eq!(
        harness.session.document().undo_labels().collect::<Vec<_>>(),
        ["Add rectangle", "Select", "Select", "Delete"]
    );
}

/// Regression (#312): an operation chosen in the context menu says what its key would say: a
/// refusal, in the Info editor.
#[test]
fn operations_chosen_in_the_context_menu_say_why_they_were_refused() {
    use koebi_doc::ops;

    let mut harness = Harness::new();
    // P on the page, T in a group parented to P; both selected, T active.
    let (mut document, page) = ops::new_document().unwrap();
    let square = |document: &mut koebi_doc::Document, x: f64| {
        let shape = ops::Shape::Rectangle(Vector::new(10.0, 10.0));
        let square = ops::add_shape(document, page.stack, shape).unwrap();
        ops::set_location(document, square, Vector::new(x, 40.0)).unwrap();
        square
    };
    let p = square(&mut document, 40.0);
    let t = square(&mut document, 80.0);
    let holder = ops::group(&mut document, &[t]).unwrap();
    ops::parent(&mut document, holder, p).unwrap();
    let mut selection = document.selection().clone();
    selection.select(p);
    selection.select(t);
    document.select(selection, "Select");
    document.reset_history();
    harness.session = Session::new(document);
    harness.frame();
    let at = harness.area().center();
    let refused =
        |harness: &Harness| matches!(harness.said, Some(crate::operations::Outcome::Refused(_)));
    // Group: the group would go in the holder, under P.
    context_menu(&mut harness, at, &[13]);
    assert!(refused(&harness), "{:?}", harness.said);
    // Parent ▸ Parent to Active: P lies above T.
    harness.said = None;
    context_menu(&mut harness, at, &[15, 0]);
    assert!(refused(&harness), "{:?}", harness.said);
    assert_eq!(harness.session.document().undo_labels().count(), 0);
}

/// The world bounds of what the program draws for `object`.
fn drawn_bounds(program: &koebi_doc::eval::Program, object: koebi_doc::NodeId) -> koebi_geom::Rect {
    program
        .steps()
        .iter()
        .find_map(|step| match step {
            koebi_doc::eval::Step::Draw(draw) if draw.object == Some(object) => {
                Some(draw.outline.bounds())
            }
            _ => None,
        })
        .expect("the object is drawn")
}

#[test]
fn a_click_selects_the_object_under_the_pointer_and_every_viewport_shows_it() {
    let Some(gpu) = koebi_testkit::gpu_or_skip(
        "a_click_selects_the_object_under_the_pointer_and_every_viewport_shows_it",
    ) else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let mut harness = Harness::sized(Vec2::new(480.0, 320.0));
    // A page holding a rectangle, nothing selected.
    let (mut document, page) = koebi_doc::ops::new_document().unwrap();
    let rectangle = koebi_doc::ops::add_shape(
        &mut document,
        page.stack,
        koebi_doc::ops::Shape::Rectangle(Vector::new(120.0, 80.0)),
    )
    .unwrap();
    document.reset_history();
    harness.session = Session::new(document);
    let mut evaluator = koebi_doc::eval::Evaluator::new();
    let program = std::sync::Arc::clone(&evaluator.programs(harness.session.document())[0]);
    offscreen.pages = vec![std::sync::Arc::clone(&program)];
    offscreen.render(&mut harness);
    offscreen.render(&mut harness);
    // A click on the rectangle: the canvas answers before the next frame, which selects it.
    // Near its corner away from the palette, inside it and on the page.
    let bounds = drawn_bounds(&program, rectangle);
    let inside = Point::new(bounds.max.x - 10.0, bounds.max.y - 10.0);
    let at = harness.view.to_screen_f32(harness.area(), inside);
    harness.move_to(at);
    harness.button(MouseButton::Left, true);
    harness.button(MouseButton::Left, false);
    offscreen.render(&mut harness);
    harness.frame();
    assert_eq!(harness.session.selection().objects(), [rectangle]);
    assert_eq!(harness.session.selection().active(), Some(rectangle));
    assert_eq!(
        harness.session.document().undo_labels().last(),
        Some("Select")
    );
    // Every viewport shows its contour, the active one's.
    let mut overlay = crate::selection::SelectionOverlay::default();
    offscreen.pages = overlay
        .pages(
            core::slice::from_ref(&program),
            harness.session.document(),
            harness.session.selection(),
            harness.session.document().focus_revision(),
            crate::selection::SelectionStyle::resolve(&harness.design),
        )
        .to_vec();
    assert_golden(&offscreen.settled(&mut harness), "viewport_selected");
    // A click on the page beside it deselects everything.
    let beside = harness
        .view
        .to_screen_f32(harness.area(), Point::new(280.0, 200.0));
    harness.move_to(beside);
    harness.button(MouseButton::Left, true);
    harness.button(MouseButton::Left, false);
    offscreen.render(&mut harness);
    harness.frame();
    assert!(harness.session.selection().is_empty());
    // A click on the palette chooses its tool and selects nothing.
    let (_, select) = palette::buttons(
        harness.area(),
        (Mode::Object, harness.capabilities),
        harness.style().palette,
    )
    .next()
    .expect("the Select tool's button");
    harness.move_to(select.center());
    harness.button(MouseButton::Left, true);
    harness.button(MouseButton::Left, false);
    offscreen.render(&mut harness);
    harness.frame();
    assert!(harness.session.selection().is_empty());
    assert_eq!(
        harness.session.context().tools.last(Mode::Object),
        Some("select")
    );
    gpu.assert_no_validation_errors();
}

#[test]
fn a_drag_from_an_object_moves_it_and_one_from_nothing_draws_a_box() {
    let Some(gpu) = koebi_testkit::gpu_or_skip(
        "a_drag_from_an_object_moves_it_and_one_from_nothing_draws_a_box",
    ) else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let mut harness = Harness::sized(Vec2::new(480.0, 320.0));
    // Two rectangles: one about the origin, one moved to the page's middle.
    let (mut document, page) = koebi_doc::ops::new_document().unwrap();
    let shape = koebi_doc::ops::Shape::Rectangle(Vector::new(40.0, 30.0));
    let first = koebi_doc::ops::add_shape(&mut document, page.stack, shape.clone()).unwrap();
    let second = koebi_doc::ops::add_shape(&mut document, page.stack, shape).unwrap();
    koebi_doc::ops::set_location(&mut document, first, Vector::new(60.0, 50.0)).unwrap();
    koebi_doc::ops::set_location(&mut document, second, Vector::new(200.0, 140.0)).unwrap();
    document.reset_history();
    harness.session = Session::new(document);
    let program = |harness: &Harness| {
        let mut evaluator = koebi_doc::eval::Evaluator::new();
        std::sync::Arc::clone(&evaluator.programs(harness.session.document())[0])
    };
    offscreen.pages = vec![program(&harness)];
    harness.pages = vec![program(&harness)];
    offscreen.render(&mut harness);
    offscreen.render(&mut harness);
    let world = |harness: &Harness, object| {
        koebi_doc::transforms::world(harness.session.document().graph(), object) * Point::ORIGIN
    };
    // Press on the first rectangle; the canvas answers what lies there.
    let start = harness
        .view
        .to_screen_f32(harness.area(), world(&harness, first));
    harness.move_to(start);
    harness.button(MouseButton::Left, true);
    offscreen.render(&mut harness);
    harness.frame();
    // Dragged 40 pixels right and 20 down, in steps: it moves as many document units.
    let before = world(&harness, first);
    for step in 1..=4 {
        harness.move_to(start + Vec2::new(10.0, 5.0) * step as f32);
        harness.frame();
    }
    assert!(
        harness.session.owner().is_some(),
        "a gesture is in progress"
    );
    harness.button(MouseButton::Left, false);
    harness.frame();
    let zoom = harness.view.camera.zoom;
    let moved = world(&harness, first) - before;
    assert!(
        (moved - Vector::new(40.0 / zoom, 20.0 / zoom)).length() < 1e-3,
        "{moved:?}"
    );
    assert_eq!(harness.session.owner(), None);
    assert_eq!(harness.session.selection().objects(), [first]);
    assert_eq!(
        harness.session.document().undo_labels().collect::<Vec<_>>(),
        ["Select", "Move"]
    );
    // A drag from the page's empty corner across the second rectangle selects it alone.
    offscreen.pages = vec![program(&harness)];
    harness.pages = vec![program(&harness)];
    offscreen.render(&mut harness);
    let corner = harness
        .view
        .to_screen_f32(harness.area(), Point::new(150.0, 100.0));
    harness.move_to(corner);
    harness.button(MouseButton::Left, true);
    offscreen.render(&mut harness);
    harness.frame();
    let across = harness
        .view
        .to_screen_f32(harness.area(), Point::new(230.0, 180.0));
    harness.move_to(across);
    harness.frame();
    harness.button(MouseButton::Left, false);
    harness.frame();
    assert_eq!(harness.session.selection().objects(), [second]);
    // The marks of a selection: the second parented to the first, both selected, the first
    // active; dots at their origins, a dashed line from the child to its parent.
    harness
        .session
        .run("Parent", |document| {
            koebi_doc::ops::parent(document, second, first)
        })
        .unwrap();
    let mut selection = harness.session.selection().clone();
    selection.select(first);
    harness
        .session
        .select(tools::owner(EditorId::from_saved(1)), selection)
        .unwrap();
    let shown = program(&harness);
    harness.pages = vec![std::sync::Arc::clone(&shown)];
    offscreen.pages = crate::selection::SelectionOverlay::default()
        .pages(
            core::slice::from_ref(&shown),
            harness.session.document(),
            harness.session.selection(),
            harness.session.document().focus_revision(),
            crate::selection::SelectionStyle::resolve(&harness.design),
        )
        .to_vec();
    assert_golden(&offscreen.settled(&mut harness), "viewport_marks");
    gpu.assert_no_validation_errors();
}

/// A harness whose document holds a rectangle at (100, 80), selected; and the rectangle.
fn with_a_selected_rectangle() -> (Harness, koebi_doc::NodeId) {
    let mut harness = Harness::new();
    let (mut document, page) = koebi_doc::ops::new_document().unwrap();
    let rectangle = koebi_doc::ops::add_shape(
        &mut document,
        page.stack,
        koebi_doc::ops::Shape::Rectangle(Vector::new(40.0, 30.0)),
    )
    .unwrap();
    koebi_doc::ops::set_location(&mut document, rectangle, Vector::new(100.0, 80.0)).unwrap();
    let mut selection = koebi_doc::Selection::default();
    selection.select(rectangle);
    document.select(selection, "Select");
    document.reset_history();
    harness.session = Session::new(document);
    harness.frame();
    (harness, rectangle)
}

fn local_of(harness: &Harness, object: koebi_doc::NodeId) -> koebi_geom::Transform {
    koebi_doc::transforms::local(harness.session.document().graph(), object).unwrap()
}

#[test]
fn a_drag_with_ctrl_snaps_the_move_to_increments() {
    let Some(gpu) = koebi_testkit::gpu_or_skip("a_drag_with_ctrl_snaps_the_move_to_increments")
    else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let mut harness = Harness::sized(Vec2::new(480.0, 320.0));
    let (mut document, page) = koebi_doc::ops::new_document().unwrap();
    let shape = koebi_doc::ops::Shape::Rectangle(Vector::new(40.0, 30.0));
    let rectangle = koebi_doc::ops::add_shape(&mut document, page.stack, shape).unwrap();
    koebi_doc::ops::set_location(&mut document, rectangle, Vector::new(60.0, 50.0)).unwrap();
    document.reset_history();
    harness.session = Session::new(document);
    let mut evaluator = koebi_doc::eval::Evaluator::new();
    let program = std::sync::Arc::clone(&evaluator.programs(harness.session.document())[0]);
    offscreen.pages = vec![std::sync::Arc::clone(&program)];
    harness.pages = vec![program];
    offscreen.render(&mut harness);
    offscreen.render(&mut harness);
    let by = |harness: &Harness, x: f64, y: f64| {
        harness.view.to_screen_f32(harness.area(), Point::new(x, y))
            - harness.view.to_screen_f32(harness.area(), Point::ORIGIN)
    };
    // Press on the rectangle, then drag it 17 mm right and 4 up with Ctrl held: the magnet,
    // off by default, rounds the move to 10 mm increments.
    let start = harness
        .view
        .to_screen_f32(harness.area(), Point::new(60.0, 50.0));
    harness.move_to(start);
    harness.button(MouseButton::Left, true);
    offscreen.render(&mut harness);
    harness.frame();
    harness.hold(Modifiers::LEFT_CTRL);
    for step in 1..=4 {
        harness.move_to(start + by(&harness, 17.0, -4.0) * (step as f32 / 4.0));
        harness.frame();
    }
    assert_eq!(
        local_of(&harness, rectangle).location,
        Vector::new(80.0, 50.0)
    );
    // Without Ctrl, the move follows the pointer again.
    harness.hold(Modifiers::NONE);
    harness.move_to(start + by(&harness, 17.0, -4.0));
    harness.frame();
    let location = local_of(&harness, rectangle).location;
    assert!(
        (location - Vector::new(77.0, 46.0)).length() < 1e-3,
        "{location:?}"
    );
    harness.button(MouseButton::Left, false);
    harness.frame();
    assert_eq!(
        harness.session.document().undo_labels().collect::<Vec<_>>(),
        ["Select", "Move"]
    );
    gpu.assert_no_validation_errors();
}

/// Whether `a` and `b` are within a thousandth of a document unit.
fn same_point(a: Point, b: Point) -> bool {
    (a - b).length() < 1e-3
}

#[test]
fn the_cursor_tool_places_the_cursor_where_pressed_and_r_turns_it() {
    let mut harness = Harness::new();
    let at = harness.area().center() + Vec2::new(40.0, 10.0);
    harness.move_to(at);
    harness.frame();
    harness.press(Key::E);
    harness.frame();
    assert_eq!(
        tools::current(&harness.session, harness.capabilities).map(Tool::id),
        Some("cursor")
    );
    assert!(!harness.session.context().cursor.placed);
    // A press places it under the pointer; it follows until the button is released.
    harness.button(MouseButton::Left, true);
    harness.frame();
    let cursor = harness.session.context().cursor;
    assert!(cursor.placed);
    assert!(same_point(cursor.position, harness.under(at)));
    let to = at + Vec2::new(30.0, -20.0);
    harness.move_to(to);
    harness.frame();
    harness.button(MouseButton::Left, false);
    harness.frame();
    harness.move_to(at);
    harness.frame();
    let placed = harness.session.context().cursor.position;
    assert!(same_point(placed, harness.under(to)), "{placed:?}");
    // R turns it with the pointer about it; Escape puts it back.
    let center = harness.view.to_screen_f32(harness.area(), placed);
    harness.move_to(center + Vec2::new(50.0, 0.0));
    harness.frame();
    harness.press(Key::R);
    harness.frame();
    harness.move_to(center + Vec2::new(0.0, 50.0));
    harness.frame();
    let turned = harness.session.context().cursor.rotation;
    assert!(
        (turned - core::f64::consts::FRAC_PI_2).abs() < 1e-3,
        "{turned}"
    );
    assert_eq!(harness.session.context().cursor.position, placed);
    harness.press(Key::Escape);
    harness.frame();
    assert_eq!(harness.session.context().cursor.rotation, 0.0);
    // Confirmed with a click, the turn stays.
    harness.move_to(center + Vec2::new(50.0, 0.0));
    harness.frame();
    harness.press(Key::R);
    harness.frame();
    harness.move_to(center + Vec2::new(50.0, -50.0));
    harness.frame();
    harness.button(MouseButton::Left, true);
    harness.frame();
    harness.button(MouseButton::Left, false);
    harness.frame();
    let turned = harness.session.context().cursor.rotation;
    assert!(
        (turned + core::f64::consts::FRAC_PI_4).abs() < 1e-3,
        "{turned}"
    );
    assert_eq!(harness.session.context().cursor.position, placed);
    // The cursor is no part of the document: nothing to undo.
    assert_eq!(harness.session.document().undo_labels().count(), 0);
}

#[test]
fn shift_and_the_right_button_place_the_cursor_under_any_tool() {
    let mut harness = Harness::new();
    assert_eq!(
        tools::current(&harness.session, harness.capabilities).map(Tool::id),
        Some("select")
    );
    let at = harness.area().center() + Vec2::new(-60.0, 25.0);
    harness.move_to(at);
    harness.frame();
    harness.hold(Modifiers::LEFT_SHIFT);
    harness.button(MouseButton::Right, true);
    harness.frame();
    assert!(same_point(
        harness.session.context().cursor.position,
        harness.under(at)
    ));
    let to = at + Vec2::new(20.0, 20.0);
    harness.move_to(to);
    harness.frame();
    harness.button(MouseButton::Right, false);
    harness.frame();
    harness.hold(Modifiers::NONE);
    assert!(same_point(
        harness.session.context().cursor.position,
        harness.under(to)
    ));
    // The canvas's context menu stays closed, and a right click alone still opens it.
    assert!(!harness.view.context.is_open());
    harness.button(MouseButton::Right, true);
    harness.frame();
    harness.button(MouseButton::Right, false);
    harness.frame();
    assert!(harness.view.context.is_open());
}

#[test]
fn the_snap_pie_chooses_by_direction_or_by_click() {
    let (mut harness, rectangle) = with_a_selected_rectangle();
    cursor_2d::place(&mut harness.session, Point::new(30.0, 40.0));
    let at = harness.area().center();
    harness.move_to(at);
    harness.frame();
    // Shift+S held: the pie opens where the pointer is; up, then S released: Selection to
    // Cursor.
    harness.hold(Modifiers::LEFT_SHIFT);
    harness.key(Key::S, true);
    harness.frame();
    harness.hold(Modifiers::NONE);
    assert!(harness.view.pie.is_open());
    harness.move_to(at + Vec2::new(4.0, -60.0));
    harness.frame();
    assert_eq!(
        local_of(&harness, rectangle).location,
        Vector::new(100.0, 80.0)
    );
    harness.key(Key::S, false);
    harness.frame();
    assert!(!harness.view.pie.is_open());
    assert_eq!(
        local_of(&harness, rectangle).location,
        Vector::new(30.0, 40.0)
    );
    assert_eq!(
        harness.session.document().undo_labels().last(),
        Some("Selection to Cursor")
    );
    // Tapped, it waits for a click: the bottom left item, Cursor to World Origin.
    harness.move_to(at);
    harness.frame();
    harness.hold(Modifiers::LEFT_SHIFT);
    harness.press(Key::S);
    harness.frame();
    harness.hold(Modifiers::NONE);
    harness.frame();
    assert!(harness.view.pie.is_open());
    harness.move_to(at + Vec2::new(-50.0, 50.0));
    harness.frame();
    harness.button(MouseButton::Left, true);
    harness.frame();
    harness.button(MouseButton::Left, false);
    harness.frame();
    assert!(!harness.view.pie.is_open());
    assert_eq!(harness.session.context().cursor.position, Point::ORIGIN);
    // The click chose; the Select tool did not see it.
    assert_eq!(harness.session.selection().objects(), [rectangle]);
}

#[test]
fn the_2d_cursor_and_the_snap_pie_golden() {
    let Some(gpu) = koebi_testkit::gpu_or_skip("the_2d_cursor_and_the_snap_pie_golden") else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let (mut harness, _) = with_a_selected_rectangle();
    harness.rect = Rect::from_origin_size(Vec2::ZERO, Vec2::new(480.0, 320.0));
    let mut evaluator = koebi_doc::eval::Evaluator::new();
    offscreen.pages = vec![std::sync::Arc::clone(
        &evaluator.programs(harness.session.document())[0],
    )];
    harness.frame();
    // The cursor turned a twelfth of a turn, below the rectangle, with the 2D Cursor tool.
    cursor_2d::place(&mut harness.session, Point::new(130.0, 125.0));
    harness.session.context_mut().cursor.rotation = core::f64::consts::FRAC_PI_6;
    let tool = &tools::cursor::CURSOR_TOOL;
    tools::choose(&mut harness.session, tool);
    let away = harness.area().min + Vec2::new(300.0, 40.0);
    harness.move_to(away);
    assert_golden(&offscreen.settled(&mut harness), "viewport_cursor");
    // The snap pie, pointing left: Cursor to Grid.
    let at = harness.area().center() + Vec2::new(20.0, 30.0);
    harness.move_to(at);
    harness.frame();
    harness.hold(Modifiers::LEFT_SHIFT);
    harness.key(Key::S, true);
    harness.frame();
    harness.hold(Modifiers::NONE);
    harness.move_to(at + Vec2::new(-60.0, 4.0));
    assert_golden(&offscreen.settled(&mut harness), "viewport_snap_pie");
    assert_eq!(harness.view.pie.pointed(), Some(0));
    harness.key(Key::S, false);
    harness.press(Key::Escape);
    harness.frame();
    gpu.assert_no_validation_errors();
}

#[test]
fn g_moves_the_selection_with_the_pointer_until_a_click() {
    let (mut harness, rectangle) = with_a_selected_rectangle();
    let start = harness.area().center();
    harness.move_to(start);
    harness.frame();
    harness.press(Key::G);
    harness.frame();
    assert!(
        harness.session.owner().is_some(),
        "a gesture is in progress"
    );
    harness.move_to(start + Vec2::new(30.0, 0.0));
    harness.frame();
    // X keeps the move along x: the vertical motion does not count.
    harness.press(Key::X);
    harness.move_to(start + Vec2::new(60.0, 25.0));
    harness.frame();
    let zoom = harness.view.camera.zoom;
    let location = local_of(&harness, rectangle).location;
    assert!(
        (location - Vector::new(100.0 + 60.0 / zoom, 80.0)).length() < 1e-3,
        "{location:?}"
    );
    // A click confirms: one step.
    harness.button(MouseButton::Left, true);
    harness.frame();
    harness.button(MouseButton::Left, false);
    harness.frame();
    assert_eq!(harness.session.owner(), None);
    assert_eq!(
        harness.session.document().undo_labels().last(),
        Some("Move")
    );
    assert!(harness.view.modal.is_none());
}

/// #417: the modifiers a transform reads (Shift for precision, Ctrl to snap) keep nothing from
/// ending it.
#[test]
fn a_move_ends_whatever_modifiers_are_held() {
    let (mut harness, rectangle) = with_a_selected_rectangle();
    let before = local_of(&harness, rectangle);
    let start = harness.area().center();
    let held = [
        Modifiers::LEFT_CTRL,
        Modifiers::LEFT_SHIFT,
        Modifiers::LEFT_ALT,
        Modifiers::LEFT_CTRL.union(Modifiers::LEFT_SHIFT),
    ];
    for (modifiers, is_escape) in held.into_iter().flat_map(|m| [(m, true), (m, false)]) {
        harness.move_to(start);
        harness.frame();
        harness.press(Key::G);
        harness.frame();
        harness.move_to(start + Vec2::new(30.0, 0.0));
        harness.frame();
        assert_ne!(local_of(&harness, rectangle), before);
        harness.hold(modifiers);
        if is_escape {
            harness.press(Key::Escape);
        } else {
            harness.button(MouseButton::Right, true);
        }
        harness.frame();
        harness.button(MouseButton::Right, false);
        harness.hold(Modifiers::NONE);
        harness.frame();
        let what = format!("{modifiers:?}, Escape: {is_escape}");
        assert_eq!(harness.session.owner(), None, "{what}");
        assert_eq!(local_of(&harness, rectangle), before, "{what}");
        // The right button ended the move: it opens no menu and leaves the 2D cursor.
        assert!(!harness.view.context.is_open(), "{what}");
    }
}

#[test]
fn r_turns_and_escape_puts_everything_back_and_s_scales_along_an_axis() {
    let (mut harness, rectangle) = with_a_selected_rectangle();
    let pivot = harness
        .view
        .camera
        .screen(harness.area(), Point::new(100.0, 80.0));
    let before = local_of(&harness, rectangle);
    // R from the pivot's right; a quarter turn of the pointer about it.
    harness.move_to(pivot + Vec2::new(100.0, 0.0));
    harness.frame();
    harness.press(Key::R);
    harness.frame();
    harness.move_to(pivot + Vec2::new(70.0, 70.0));
    harness.frame();
    harness.move_to(pivot + Vec2::new(0.0, 100.0));
    harness.frame();
    let turned = local_of(&harness, rectangle);
    assert!(
        (turned.rotation - core::f64::consts::FRAC_PI_2).abs() < 1e-3,
        "{turned:?}"
    );
    harness.press(Key::Escape);
    harness.frame();
    assert_eq!(harness.session.owner(), None);
    assert_eq!(local_of(&harness, rectangle), before);
    assert!(harness.session.document().undo_labels().next().is_none());
    // S from 50 pixels to 100 pixels, constrained to y: the scale doubles along y alone.
    harness.move_to(pivot + Vec2::new(0.0, 50.0));
    harness.frame();
    harness.press(Key::S);
    harness.frame();
    harness.press(Key::Y);
    harness.move_to(pivot + Vec2::new(0.0, 100.0));
    harness.frame();
    let scaled = local_of(&harness, rectangle);
    assert!(
        (scaled.scale - Vector::new(1.0, 2.0)).length() < 1e-3,
        "{scaled:?}"
    );
    harness.press(Key::Enter);
    harness.frame();
    assert_eq!(
        harness.session.document().undo_labels().last(),
        Some("Scale")
    );
}

#[test]
fn transforms_draw_their_pivot_guide_axis_and_pointer_golden() {
    let Some(gpu) =
        koebi_testkit::gpu_or_skip("transforms_draw_their_pivot_guide_axis_and_pointer_golden")
    else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let (mut harness, _) = with_a_selected_rectangle();
    harness.rect = Rect::from_origin_size(Vec2::ZERO, Vec2::new(480.0, 320.0));
    harness.frame();
    let pivot = harness
        .view
        .camera
        .screen(harness.area(), Point::new(100.0, 80.0));
    harness.move_to(pivot + Vec2::new(80.0, -20.0));
    harness.frame();
    harness.press(Key::R);
    harness.frame();
    harness.move_to(pivot + Vec2::new(60.0, 60.0));
    // A rotation has no axis: Y changes nothing.
    harness.press(Key::Y);
    assert_golden(&offscreen.settled(&mut harness), "viewport_rotate");
    harness.press(Key::Escape);
    harness.frame();
    // A scale constrained to y: its axis crosses the canvas through the pivot.
    harness.press(Key::S);
    harness.frame();
    harness.press(Key::Y);
    harness.move_to(pivot + Vec2::new(30.0, 90.0));
    assert_golden(&offscreen.settled(&mut harness), "viewport_scale");
    harness.press(Key::Escape);
    harness.frame();
    // A move with typed values: their label at the canvas's bottom left.
    harness.press(Key::G);
    harness.frame();
    harness.input.typed("12");
    harness.frame();
    harness.press(Key::Tab);
    harness.frame();
    harness.input.typed("-3.5");
    assert_golden(&offscreen.settled(&mut harness), "viewport_typed");
    // Confirmed: the redo panel holds its values.
    harness.press(Key::Enter);
    harness.frame();
    assert_golden(&offscreen.settled(&mut harness), "viewport_redo");
    harness.press(Key::Escape);
    harness.frame();
    gpu.assert_no_validation_errors();
}

#[test]
fn a_snapped_move_rings_its_target_and_dots_the_candidates_golden() {
    let Some(gpu) = koebi_testkit::gpu_or_skip(
        "a_snapped_move_rings_its_target_and_dots_the_candidates_golden",
    ) else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let mut harness = Harness::sized(Vec2::new(480.0, 320.0));
    // Two squares; the magnet on, to corners, by the selection's median.
    let (mut document, page) = koebi_doc::ops::new_document().unwrap();
    let shape = koebi_doc::ops::Shape::Rectangle(Vector::new(40.0, 30.0));
    let moving = koebi_doc::ops::add_shape(&mut document, page.stack, shape.clone()).unwrap();
    let other = koebi_doc::ops::add_shape(&mut document, page.stack, shape).unwrap();
    koebi_doc::ops::set_location(&mut document, moving, Vector::new(100.0, 80.0)).unwrap();
    koebi_doc::ops::set_location(&mut document, other, Vector::new(200.0, 80.0)).unwrap();
    let mut selection = koebi_doc::Selection::default();
    selection.select(moving);
    document.select(selection, "Select");
    document.reset_history();
    harness.session = Session::new(document);
    let snapping = &mut harness.session.context_mut().snapping;
    snapping.enabled = true;
    snapping.targets = koebi_doc::session::SnapTargets::VERTEX;
    snapping.base = koebi_doc::session::SnapBase::Median;
    let mut evaluator = koebi_doc::eval::Evaluator::new();
    let program = std::sync::Arc::clone(&evaluator.programs(harness.session.document())[0]);
    offscreen.pages = vec![std::sync::Arc::clone(&program)];
    harness.pages = vec![program];
    harness.frame();
    let start = harness.area().center();
    harness.move_to(start);
    harness.frame();
    harness.press(Key::G);
    harness.frame();
    // Near the other square's top left corner: the median lands on it.
    let by = harness
        .view
        .to_screen_f32(harness.area(), Point::new(78.0, -14.0))
        - harness.view.to_screen_f32(harness.area(), Point::ORIGIN);
    harness.move_to(start + by);
    harness.frame();
    assert_eq!(
        local_of(&harness, moving).location,
        Vector::new(180.0, 65.0)
    );
    // The canvas draws the document as it now is.
    offscreen.pages = vec![std::sync::Arc::clone(
        &evaluator.programs(harness.session.document())[0],
    )];
    assert_golden(&offscreen.settled(&mut harness), "viewport_snap");
    harness.press(Key::Escape);
    harness.frame();
    gpu.assert_no_validation_errors();
}

#[test]
fn values_typed_during_a_transform_replace_the_pointers_and_the_redo_panel_follows() {
    let (mut harness, rectangle) = with_a_selected_rectangle();
    let start = harness.area().center();
    harness.move_to(start);
    harness.frame();
    harness.press(Key::G);
    harness.frame();
    // The pointer moves, then values are typed: they win.
    harness.move_to(start + Vec2::new(40.0, 40.0));
    harness.frame();
    harness.input.typed("12");
    harness.frame();
    harness.press(Key::Tab);
    harness.frame();
    harness.input.typed("5mm");
    harness.frame();
    let location = local_of(&harness, rectangle).location;
    assert!(
        (location - Vector::new(112.0, 85.0)).length() < 1e-9,
        "{location:?}"
    );
    harness.press(Key::Enter);
    harness.frame();
    assert_eq!(
        harness.session.document().undo_labels().last(),
        Some("Move")
    );
    // The redo panel holds the move, until something else changes the document.
    let done = harness.view.redo.last().expect("the last transform");
    assert_eq!(done.change, Change::Move(Vector::new(12.0, 5.0)));
    harness
        .session
        .run("Rename", |document| {
            document.apply(koebi_doc::Edit::Rename {
                node: rectangle,
                name: "Box".into(),
            })
        })
        .unwrap();
    harness.frame();
    assert!(harness.view.redo.last().is_none());
    // R with a typed angle turns by it.
    harness.press(Key::R);
    harness.frame();
    harness.input.typed("90");
    harness.frame();
    harness.press(Key::Enter);
    harness.frame();
    let turned = local_of(&harness, rectangle);
    assert!(
        (turned.rotation - core::f64::consts::FRAC_PI_2).abs() < 1e-9,
        "{turned:?}"
    );
}

#[test]
fn ctrl_snaps_a_move_to_increments_and_the_magnet_to_corners() {
    let (mut harness, rectangle) = with_a_selected_rectangle();
    let start = harness.area().center();
    // A motion in millimeters, on the screen.
    let by = |harness: &Harness, x: f64, y: f64| {
        harness.view.to_screen_f32(harness.area(), Point::new(x, y))
            - harness.view.to_screen_f32(harness.area(), Point::ORIGIN)
    };
    harness.move_to(start);
    harness.frame();
    // The magnet off by default: Ctrl turns it on, increments of 10 mm.
    harness.press(Key::G);
    harness.frame();
    harness.hold(Modifiers::LEFT_CTRL);
    harness.move_to(start + by(&harness, 17.0, -4.0));
    harness.frame();
    let location = local_of(&harness, rectangle).location;
    assert!(
        (location - Vector::new(120.0, 80.0)).length() < 1e-6,
        "{location:?}"
    );
    harness.hold(Modifiers::NONE);
    harness.press(Key::Escape);
    harness.frame();
    // Another square at (200, 80); the magnet on, to corners: the median lands on its corner.
    let (mut document, page) = koebi_doc::ops::new_document().unwrap();
    let shape = koebi_doc::ops::Shape::Rectangle(Vector::new(40.0, 30.0));
    let moving = koebi_doc::ops::add_shape(&mut document, page.stack, shape.clone()).unwrap();
    let other = koebi_doc::ops::add_shape(&mut document, page.stack, shape).unwrap();
    koebi_doc::ops::set_location(&mut document, moving, Vector::new(100.0, 80.0)).unwrap();
    koebi_doc::ops::set_location(&mut document, other, Vector::new(200.0, 80.0)).unwrap();
    let mut selection = koebi_doc::Selection::default();
    selection.select(moving);
    document.select(selection, "Select");
    harness.session = Session::new(document);
    let snapping = &mut harness.session.context_mut().snapping;
    snapping.enabled = true;
    snapping.targets = koebi_doc::session::SnapTargets::VERTEX;
    snapping.base = koebi_doc::session::SnapBase::Median;
    let mut evaluator = koebi_doc::eval::Evaluator::new();
    harness.pages = vec![std::sync::Arc::clone(
        &evaluator.programs(harness.session.document())[0],
    )];
    harness.frame();
    harness.move_to(start);
    harness.frame();
    harness.press(Key::G);
    harness.frame();
    // Near the other square's top left corner (180, 65): 78 mm right and 14 up, about.
    harness.move_to(start + by(&harness, 78.0, -14.0));
    harness.frame();
    let landed = local_of(&harness, moving).location;
    assert!(
        (landed - Vector::new(180.0, 65.0)).length() < 1e-6,
        "{landed:?}"
    );
    harness.press(Key::Enter);
    harness.frame();
}

/// The programs of `harness`'s pages, as its frames evaluate them.
fn programs(harness: &mut Harness) -> Vec<std::sync::Arc<koebi_doc::eval::Program>> {
    harness
        .evaluator
        .programs(harness.session.document())
        .to_vec()
}

/// The program of `page` in `harness`.
fn program_of(harness: &mut Harness, page: koebi_doc::NodeId) -> koebi_doc::eval::Program {
    let programs = programs(harness);
    let program = programs.iter().find(|program| program.page() == page);
    program.expect("the page's program").as_ref().clone()
}

/// The name of `node` in `harness`'s document.
fn name_of(harness: &Harness, node: koebi_doc::NodeId) -> String {
    let graph = harness.session.document().graph();
    graph.node(node).expect("the node").name.clone()
}

/// A harness whose document holds a second page, both framed; their pages.
fn with_two_pages() -> (Harness, [koebi_doc::NodeId; 2]) {
    let mut harness = Harness::new();
    let second = harness
        .session
        .run("New Page", koebi_doc::ops::add_page)
        .unwrap();
    let first = koebi_doc::ops::pages(harness.session.document())
        .next()
        .unwrap();
    harness.move_to(harness.area().center());
    harness.press(Key::Home);
    harness.frame();
    harness.settle();
    harness.frame();
    (harness, [first, second.page])
}

/// A click of `button` at `at`, a frame for each change.
fn click_at(harness: &mut Harness, at: Vec2, button: MouseButton) {
    harness.move_to(at);
    harness.frame();
    harness.button(button, true);
    harness.frame();
    harness.button(button, false);
    harness.frame();
}

/// Opens the Page menu on `page`'s name, goes down to its item `item` (the menu opens over its
/// last choice), then presses `keys` and Enter, a frame each.
fn page_menu(harness: &mut Harness, page: koebi_doc::NodeId, item: usize, keys: &[Key]) {
    let name = harness.view.pages.name(page).expect("a name");
    click_at(harness, name.center(), MouseButton::Right);
    assert!(harness.view.pages.is_menu_open());
    for _ in 0..8 {
        if harness.view.pages.menu_item() == Some(item) {
            break;
        }
        harness.press(Key::Down);
        harness.frame();
    }
    assert_eq!(harness.view.pages.menu_item(), Some(item));
    for key in keys.iter().copied().chain([Key::Enter]) {
        harness.press(key);
        harness.frame();
    }
}

#[test]
fn pages_show_their_names_above_them_and_a_press_on_one_activates_its_page() {
    let (mut harness, [first, second]) = with_two_pages();
    assert_eq!(name_of(&harness, first), "Page 1");
    assert_eq!(name_of(&harness, second), "Page 2");
    // Each name lies above its page's top left corner.
    for page in [first, second] {
        let name = harness.view.pages.name(page).expect("a name");
        let bounds = program_of(&mut harness, page).bounds();
        let corner = harness.view.to_screen_f32(harness.area(), bounds.min);
        assert!((name.min.x - corner.x).abs() < 1e-3, "{name:?} {corner:?}");
        assert!(name.max.y < corner.y && name.max.y > corner.y - 10.0);
    }
    // Fit Document frames both pages.
    let both = program_of(&mut harness, first)
        .bounds()
        .union(program_of(&mut harness, second).bounds());
    let room = harness.style().pages.room();
    let fitted = View::fitted_pages(harness.area(), both, room).expect("a camera");
    assert_eq!(harness.view.camera, fitted);
    // The first page is active until another is pressed; the selection stays.
    let rectangle = harness
        .session
        .run("Add", |document| {
            let stack = koebi_doc::ops::page_stack(document, first).expect("a stack");
            let shape = koebi_doc::ops::Shape::Rectangle(Vector::new(40.0, 30.0));
            koebi_doc::ops::add_shape(document, stack, shape)
        })
        .unwrap();
    let mut selection = koebi_doc::Selection::default();
    selection.select(rectangle);
    harness
        .session
        .select(tools::owner(EditorId::from_saved(1)), selection)
        .unwrap();
    harness.frame();
    assert_eq!(
        koebi_doc::ops::active_page(harness.session.document()),
        Some(first)
    );
    let name = harness.view.pages.name(second).expect("a name");
    click_at(&mut harness, name.center(), MouseButton::Left);
    let document = harness.session.document();
    assert_eq!(document.selection().page(), Some(second));
    assert_eq!(document.undo_labels().last(), Some("Activate page"));
    // The Select tool left the press alone: the rectangle is still selected.
    assert_eq!(harness.session.selection().objects(), [rectangle]);
    // A right click on a name opens the Page menu, not the canvas's.
    click_at(&mut harness, name.center(), MouseButton::Right);
    assert!(harness.view.pages.is_menu_open());
    assert!(!harness.view.context.is_open());
}

#[test]
fn a_drag_of_a_name_moves_its_page_with_what_it_holds_as_one_undo_step() {
    let (mut harness, rectangle) = with_a_selected_rectangle();
    let page = koebi_doc::ops::pages(harness.session.document())
        .next()
        .unwrap();
    harness.frame();
    let origin = |harness: &Harness| {
        koebi_doc::transforms::world(harness.session.document().graph(), rectangle) * Point::ORIGIN
    };
    let (before, zoom) = (origin(&harness), harness.view.camera.zoom);
    let name = harness.view.pages.name(page).expect("a name");
    let drag = |harness: &mut Harness, by: Vec2| {
        harness.move_to(name.center());
        harness.frame();
        harness.button(MouseButton::Left, true);
        harness.frame();
        harness.move_to(name.center() + by * 0.5);
        harness.frame();
        harness.move_to(name.center() + by);
        harness.frame();
    };
    drag(&mut harness, Vec2::new(60.0, 40.0));
    harness.button(MouseButton::Left, false);
    harness.frame();
    let motion = Vector::new(60.0, 40.0) / zoom;
    let position = program_of(&mut harness, page).position();
    // As exact as the pointer's f32 coordinates.
    assert!((position - motion).length() < 1e-4, "{position:?}");
    assert!((origin(&harness) - (before + motion)).length() < 1e-4);
    // One step, the selection untouched by the press.
    let document = harness.session.document();
    assert_eq!(document.undo_labels().collect::<Vec<_>>(), ["Move page"]);
    assert_eq!(harness.session.selection().objects(), [rectangle]);
    harness.session.undo().unwrap();
    assert!(program_of(&mut harness, page).position().length() < 1e-12);
    assert!((origin(&harness) - before).length() < 1e-9);
    // Escape puts the page back while the button is down; it stays put until released. (A
    // second later: not a double click.)
    let later = harness.input.time() + Duration::from_secs(1);
    harness.input.set_time(later);
    harness.frame();
    drag(&mut harness, Vec2::new(30.0, 0.0));
    assert!(program_of(&mut harness, page).position().length() > 1.0);
    harness.press(Key::Escape);
    harness.frame();
    harness.move_to(name.center() + Vec2::new(80.0, 0.0));
    harness.frame();
    harness.button(MouseButton::Left, false);
    harness.frame();
    assert!(program_of(&mut harness, page).position().length() < 1e-12);
    assert!((origin(&harness) - before).length() < 1e-9);
    assert_eq!(harness.session.document().undo_labels().count(), 0);
}

#[test]
fn the_page_menu_clips_resizes_adds_and_defines_the_preview() {
    let (mut harness, [first, second]) = with_two_pages();
    // Clip Contents to Page, a toggle.
    page_menu(&mut harness, first, 3, &[]);
    assert!(program_of(&mut harness, first).clip().is_some());
    let labels = |harness: &Harness| {
        harness
            .session
            .document()
            .undo_labels()
            .last()
            .map(str::to_owned)
    };
    assert_eq!(labels(&harness).as_deref(), Some("Clip Contents to Page"));
    page_menu(&mut harness, first, 3, &[]);
    assert!(program_of(&mut harness, first).clip().is_none());
    // Resize ▸ A4 Portrait.
    page_menu(&mut harness, second, 2, &[Key::Right, Key::Down]);
    assert_eq!(
        program_of(&mut harness, second).size(),
        Vector::new(210.0, 297.0)
    );
    assert_eq!(labels(&harness).as_deref(), Some("Resize page"));
    // New Page: after the last, and active.
    page_menu(&mut harness, first, 5, &[]);
    let pages: Vec<_> = koebi_doc::ops::pages(harness.session.document()).collect();
    assert_eq!(pages.len(), 3);
    assert_eq!(name_of(&harness, pages[2]), "Page 3");
    assert_eq!(
        harness.session.document().selection().page(),
        Some(pages[2])
    );
    assert_eq!(labels(&harness).as_deref(), Some("New Page"));
    // Define Preview ▸ Whole Page: this page, at once.
    page_menu(&mut harness, second, 0, &[Key::Right]);
    assert_eq!(harness.chosen, Some(PreviewZone::Page(second)));
    // Define Preview ▸ Zone…: the zone tool, from the page's middle.
    page_menu(&mut harness, second, 0, &[Key::Right, Key::Down]);
    let zone = harness.view.zone.edited().expect("the zone tool");
    let bounds = program_of(&mut harness, second).bounds();
    assert!((zone.center() - bounds.center()).length() < 1e-9);
    // From the next frame on, the tool takes the keys.
    harness.frame();
    harness.press(Key::Escape);
    harness.frame();
    assert!(!harness.view.zone.is_editing());
}

#[test]
fn a_page_is_renamed_from_its_menu_or_a_double_click() {
    let (mut harness, [first, _]) = with_two_pages();
    // From the menu: the name becomes a field, its text selected; Enter keeps the new one.
    page_menu(&mut harness, first, 1, &[]);
    harness.frame();
    assert_eq!(harness.view.pages.renamed(), Some(first));
    harness.input.typed("Cover");
    harness.frame();
    harness.press(Key::Enter);
    harness.frame();
    assert_eq!(harness.view.pages.renamed(), None);
    assert_eq!(name_of(&harness, first), "Cover");
    let document = harness.session.document();
    assert_eq!(document.undo_labels().last(), Some("Rename"));
    // A double click: Escape leaves the name as it was.
    harness.frame();
    let name = harness.view.pages.name(first).expect("a name");
    click_at(&mut harness, name.center(), MouseButton::Left);
    click_at(&mut harness, name.center(), MouseButton::Left);
    assert_eq!(harness.view.pages.renamed(), Some(first));
    harness.input.typed("Back");
    harness.frame();
    harness.press(Key::Escape);
    harness.frame();
    assert_eq!(harness.view.pages.renamed(), None);
    assert_eq!(name_of(&harness, first), "Cover");
    // The page did not move meanwhile.
    assert!(program_of(&mut harness, first).position().length() < 1e-12);
}

#[test]
fn a_custom_size_is_typed_in_a_popup_as_one_undo_step() {
    let (mut harness, [_, second]) = with_two_pages();
    let mut keys = vec![Key::Right];
    keys.extend([Key::Down; 6]);
    page_menu(&mut harness, second, 2, &keys);
    harness.frame();
    let popup = harness
        .view
        .pages
        .custom_size_popup()
        .expect("the popup of a custom size");
    // The width's field, on the popup's first row: a click edits it.
    let row = harness.styles.button.height;
    let padding = harness.styles.menu.padding_vertical + harness.styles.menu.border_width;
    let width = Vec2::new(popup.center().x, popup.min.y + padding + row * 0.5);
    click_at(&mut harness, width, MouseButton::Left);
    harness.input.typed("150");
    harness.frame();
    harness.press(Key::Enter);
    harness.frame();
    assert_eq!(
        program_of(&mut harness, second).size(),
        Vector::new(150.0, 210.0)
    );
    // A click away closes the popup: the change is one step.
    let away = harness.area().max - Vec2::splat(10.0);
    click_at(&mut harness, away, MouseButton::Left);
    assert!(harness.view.pages.custom_size_popup().is_none());
    let labels: Vec<_> = harness.session.document().undo_labels().collect();
    assert_eq!(labels.last(), Some(&"Resize page"));
    harness.session.undo().unwrap();
    assert_eq!(
        program_of(&mut harness, second).size(),
        Vector::new(297.0, 210.0)
    );
}

#[test]
fn pages_frames_names_and_menu_golden() {
    let Some(gpu) = koebi_testkit::gpu_or_skip("pages_frames_names_and_menu_golden") else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let mut harness = Harness::sized(Vec2::new(480.0, 320.0));
    // A4 landscape named Cover, then an A4 portrait page that clips a red bar across its left
    // edge, active.
    let (mut document, first) = koebi_doc::ops::new_document().unwrap();
    let second = koebi_doc::ops::add_page(&mut document).unwrap();
    let ops_done = (|| {
        koebi_doc::ops::rename(&mut document, first.page, "Cover")?;
        koebi_doc::ops::resize_page(&mut document, second.page, Vector::new(210.0, 297.0))?;
        koebi_doc::ops::set_page_clip(&mut document, second.page, true)?;
        let bar = koebi_doc::ops::add_shape(
            &mut document,
            second.stack,
            koebi_doc::ops::Shape::Rectangle(Vector::new(80.0, 40.0)),
        )?;
        let edge = 297.0 + koebi_doc::ops::PAGE_GAP;
        koebi_doc::ops::set_location(&mut document, bar, Vector::new(edge, 120.0))?;
        let red = koebi_core::LinearRgba::new(1.0, 0.0, 0.0, 1.0);
        koebi_doc::ops::set_fill(&mut document, bar, Some(red))
    })();
    ops_done.expect("the document");
    let mut selection = koebi_doc::Selection::default();
    selection.set_page(Some(second.page));
    document.select(selection, "Activate page");
    harness.session = Session::new(document);
    harness.generation += 1;
    harness.frame();
    offscreen.pages = programs(&mut harness);
    // The first page's name under the pointer.
    let name = harness.view.pages.name(first.page).expect("a name");
    harness.move_to(name.center());
    assert_golden(&offscreen.settled(&mut harness), "viewport_pages");
    // The Page menu of the second page, its sizes open.
    let name = harness.view.pages.name(second.page).expect("a name");
    harness.move_to(name.center());
    harness.frame();
    harness.button(MouseButton::Right, true);
    harness.frame();
    harness.button(MouseButton::Right, false);
    harness.frame();
    for key in [Key::Down, Key::Down, Key::Right] {
        harness.press(key);
        harness.frame();
    }
    assert_golden(&offscreen.settled(&mut harness), "viewport_page_menu");
    harness.press(Key::Escape);
    harness.frame();
    gpu.assert_no_validation_errors();
}

/// The path objects of `harness`'s document.
fn path_objects(harness: &Harness) -> Vec<koebi_doc::NodeId> {
    let graph = harness.session.document().graph();
    graph
        .nodes()
        .filter(|node| node.kind().id() == koebi_doc::kinds::path_object::KIND.id)
        .map(koebi_doc::Node::id)
        .collect()
}

/// Presses the primary button at `from` and moves it to `to` in `steps`, a frame each, the
/// button still held.
fn drag_to(harness: &mut Harness, from: Vec2, to: Vec2, steps: u16) {
    harness.move_to(from);
    harness.frame();
    harness.button(MouseButton::Left, true);
    harness.frame();
    for step in 1..=steps {
        harness.move_to(from + (to - from) * (f32::from(step) / f32::from(steps)));
        harness.frame();
    }
}

/// What the page of `harness` draws of `object`: the bounds of its outline.
fn shape_bounds(harness: &mut Harness, object: koebi_doc::NodeId) -> koebi_geom::Rect {
    let page = koebi_doc::ops::active_page(harness.session.document()).expect("a page");
    drawn_bounds(&program_of(harness, page), object)
}

/// Whether `bounds` spans `min` to `max`, within a thousandth of a document unit.
fn spans(bounds: koebi_geom::Rect, min: Point, max: Point) -> bool {
    same_point(bounds.min, min) && same_point(bounds.max, max)
}

#[test]
fn the_shape_tool_draws_a_rectangle_by_a_drag_in_the_default_style_as_one_step() {
    use koebi_core::input::{CursorShape, DrawGlyph};
    use koebi_doc::session::{DefaultStroke, DefaultStyle};

    let mut harness = Harness::new();
    let style = DefaultStyle {
        fill: Some(koebi_core::LinearRgba::new(1.0, 0.0, 0.0, 1.0)),
        stroke: Some(DefaultStroke {
            color: koebi_core::LinearRgba::new(0.0, 0.0, 1.0, 1.0),
            width: 1.5,
        }),
    };
    harness.session.context_mut().style = style;
    let from = harness.area().center() - Vec2::new(60.0, 40.0);
    let to = from + Vec2::new(120.0, 50.0);
    harness.move_to(from);
    harness.frame();
    harness.press(Key::B);
    harness.frame();
    assert_eq!(
        tools::current(&harness.session, harness.capabilities).map(Tool::id),
        Some("shape")
    );
    // The pointer over the canvas shows a crosshair and the rectangle; over the palette, the
    // arrow.
    harness.frame();
    assert_eq!(
        harness.state.cursor(),
        CursorShape::Draw(DrawGlyph::Rectangle)
    );
    let (_, button) = palette::buttons(
        harness.area(),
        (Mode::Object, harness.capabilities),
        harness.style().palette,
    )
    .next()
    .expect("a tool");
    harness.move_to(button.center());
    harness.frame();
    harness.frame();
    assert_eq!(harness.state.cursor(), CursorShape::Default);
    // Drawn while the button is held, across the box from the press to the pointer.
    drag_to(&mut harness, from, to, 4);
    let objects = path_objects(&harness);
    assert_eq!(objects.len(), 1);
    let (a, b) = (harness.under(from), harness.under(to));
    assert!(spans(shape_bounds(&mut harness, objects[0]), a, b));
    harness.button(MouseButton::Left, false);
    harness.frame();
    // Kept in the default style, selected alone and active, as one step.
    let object = objects[0];
    let document = harness.session.document();
    assert_eq!(koebi_doc::ops::style_of(document, object), Some(style));
    assert_eq!(document.selection().objects(), [object]);
    assert_eq!(document.selection().active(), Some(object));
    assert_eq!(
        document.undo_labels().collect::<Vec<_>>(),
        ["Add rectangle"]
    );
    let center = local_of(&harness, object).location;
    let middle = Point::new(f64::midpoint(a.x, b.x), f64::midpoint(a.y, b.y));
    assert!(same_point(Point::ORIGIN + center, middle), "{center:?}");
    assert!(harness.session.undo().unwrap());
    assert_eq!(path_objects(&harness).len(), 0);
    assert!(harness.session.document().selection().is_empty());
}

#[test]
fn shift_squares_alt_centers_and_escape_or_the_right_button_take_the_shape_away() {
    let mut harness = Harness::new();
    tools::choose_variant(&mut harness.session, &tools::shape::SHAPE_TOOL, 1);
    let from = harness.area().center();
    let to = from + Vec2::new(60.0, -20.0);
    // Shift and Alt: a circle around the press, as wide as the longer side of the drag.
    harness.hold(Modifiers::LEFT_SHIFT.union(Modifiers::LEFT_ALT));
    drag_to(&mut harness, from, to, 3);
    harness.button(MouseButton::Left, false);
    harness.frame();
    harness.hold(Modifiers::NONE);
    let objects = path_objects(&harness);
    assert_eq!(objects.len(), 1);
    let (a, b) = (harness.under(from), harness.under(to));
    let radius = (b.x - a.x).abs().max((b.y - a.y).abs());
    let reach = Vector::new(radius, radius);
    assert!(spans(
        shape_bounds(&mut harness, objects[0]),
        a - reach,
        a + reach
    ));
    assert_eq!(
        harness.session.document().undo_labels().collect::<Vec<_>>(),
        ["Add ellipse"]
    );
    // Escape takes the shape being drawn away, the button still held.
    let elsewhere = from + Vec2::new(-150.0, 60.0);
    drag_to(
        &mut harness,
        elsewhere,
        elsewhere + Vec2::new(40.0, 40.0),
        2,
    );
    assert_eq!(path_objects(&harness).len(), 2);
    harness.press(Key::Escape);
    harness.frame();
    assert_eq!(path_objects(&harness), objects);
    harness.button(MouseButton::Left, false);
    harness.frame();
    assert_eq!(path_objects(&harness), objects);
    // So does the right button.
    drag_to(
        &mut harness,
        elsewhere,
        elsewhere + Vec2::new(40.0, 40.0),
        2,
    );
    harness.button(MouseButton::Right, true);
    harness.frame();
    harness.button(MouseButton::Right, false);
    harness.button(MouseButton::Left, false);
    harness.frame();
    assert_eq!(path_objects(&harness), objects);
    assert!(!harness.view.pages.is_menu_open());
    assert_eq!(harness.session.document().undo_labels().count(), 1);
}

#[test]
fn a_click_adds_the_preset_shape_and_ctrl_snaps_the_drawing_to_increments() {
    let mut harness = Harness::new();
    tools::choose_variant(&mut harness.session, &tools::shape::SHAPE_TOOL, 2);
    // A click: the preset triangle, to the right and down from the point.
    let at = harness
        .view
        .to_screen_f32(harness.area(), Point::new(50.0, 40.0));
    let corner = harness.under(at);
    click_at(&mut harness, at, MouseButton::Left);
    let objects = path_objects(&harness);
    assert_eq!(objects.len(), 1);
    let preset = Vector::new(tools::shape::PRESET, tools::shape::PRESET);
    assert!(spans(
        shape_bounds(&mut harness, objects[0]),
        corner,
        corner + preset
    ));
    assert_eq!(
        harness.session.document().undo_labels().collect::<Vec<_>>(),
        ["Add triangle"]
    );
    assert!(harness.session.undo().unwrap());
    // Ctrl turns the magnet on: the press and the pointer land on increments of the world.
    let screen = |harness: &Harness, x: f64, y: f64| {
        harness.view.to_screen_f32(harness.area(), Point::new(x, y))
    };
    let (from, to) = (screen(&harness, 71.3, 52.2), screen(&harness, 118.9, 87.6));
    harness.hold(Modifiers::LEFT_CTRL);
    drag_to(&mut harness, from, to, 3);
    harness.button(MouseButton::Left, false);
    harness.frame();
    harness.hold(Modifiers::NONE);
    let objects = path_objects(&harness);
    assert_eq!(objects.len(), 1);
    let bounds = shape_bounds(&mut harness, objects[0]);
    assert!(
        spans(bounds, Point::new(70.0, 50.0), Point::new(120.0, 90.0)),
        "{bounds:?}"
    );
}

#[test]
fn a_right_click_on_the_shape_tool_lists_its_variants() {
    use koebi_core::input::{CursorShape, DrawGlyph};

    let mut harness = Harness::new();
    let style = harness.style().palette;
    let (tool, button) =
        palette::buttons(harness.area(), (Mode::Object, harness.capabilities), style)
            .nth(2)
            .expect("the Shape tool's button");
    assert_eq!(tool.id(), "shape");
    click_at(&mut harness, button.center(), MouseButton::Right);
    assert!(harness.view.palette.is_menu_open());
    // The canvas's context menu leaves the palette alone.
    assert!(!harness.view.context.is_open());
    // The menu opens on the variant in use; down to the ellipse.
    for _ in 0..4 {
        if harness.view.palette.menu_item() == Some(1) {
            break;
        }
        harness.press(Key::Down);
        harness.frame();
    }
    assert_eq!(harness.view.palette.menu_item(), Some(1));
    harness.press(Key::Enter);
    harness.frame();
    // One of several, shown chosen: the menu stays open for the options.
    assert!(harness.view.palette.is_menu_open());
    harness.press(Key::Escape);
    harness.frame();
    assert!(!harness.view.palette.is_menu_open());
    // It is the variant and the tool in use, as the pointer over the canvas shows.
    let variant = tools::variant_of(&tools::shape::SHAPE_TOOL, &harness.session);
    assert_eq!(variant.map(|variant| variant.id), Some("ellipse"));
    assert_eq!(
        tools::current(&harness.session, harness.capabilities).map(Tool::id),
        Some("shape")
    );
    harness.move_to(harness.area().center());
    harness.frame();
    harness.frame();
    assert_eq!(
        harness.state.cursor(),
        CursorShape::Draw(DrawGlyph::Ellipse)
    );
    // A tool without variants opens nothing.
    let (_, select) = palette::buttons(harness.area(), (Mode::Object, harness.capabilities), style)
        .next()
        .expect("the Select tool's button");
    click_at(&mut harness, select.center(), MouseButton::Right);
    assert!(!harness.view.palette.is_menu_open());
}

#[test]
fn the_shape_tool_drawing_and_its_palette_golden() {
    let Some(gpu) = koebi_testkit::gpu_or_skip("the_shape_tool_drawing_and_its_palette_golden")
    else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let mut harness = Harness::sized(Vec2::new(480.0, 320.0));
    let mut evaluator = koebi_doc::eval::Evaluator::new();
    tools::choose(&mut harness.session, &tools::shape::SHAPE_TOOL);
    // A rectangle drawn with the magnet (Ctrl), the button still held: its corners on
    // increments of the world.
    let screen = |harness: &Harness, x: f64, y: f64| {
        harness.view.to_screen_f32(harness.area(), Point::new(x, y))
    };
    let (from, to) = (screen(&harness, 60.0, 40.0), screen(&harness, 151.0, 109.0));
    harness.hold(Modifiers::LEFT_CTRL);
    drag_to(&mut harness, from, to, 3);
    offscreen.pages = evaluator.programs(harness.session.document()).to_vec();
    assert_golden(&offscreen.settled(&mut harness), "viewport_shape_drawing");
    harness.hold(Modifiers::NONE);
    harness.button(MouseButton::Left, false);
    harness.frame();
    // The palette's menu of the Shape tool's variants.
    let style = harness.style().palette;
    let (_, button) = palette::buttons(harness.area(), (Mode::Object, harness.capabilities), style)
        .nth(2)
        .expect("the Shape tool's button");
    click_at(&mut harness, button.center(), MouseButton::Right);
    offscreen.pages = evaluator.programs(harness.session.document()).to_vec();
    assert_golden(&offscreen.settled(&mut harness), "viewport_shape_variants");
    harness.press(Key::Escape);
    harness.frame();
    gpu.assert_no_validation_errors();
}

#[test]
fn the_add_menu_and_the_object_menu_golden() {
    let Some(gpu) = koebi_testkit::gpu_or_skip("the_add_menu_and_the_object_menu_golden") else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let (selected, _) = with_a_selected_rectangle();
    // High enough for the whole Object menu.
    let mut harness = Harness::sized(Vec2::new(480.0, 520.0));
    harness.session = selected.session;
    harness.generation += 1;
    let mut evaluator = koebi_doc::eval::Evaluator::new();
    offscreen.pages = evaluator.programs(harness.session.document()).to_vec();
    harness.frame();
    // Shift+A, beside the rectangle: the shapes, then the curves.
    let at = harness
        .view
        .to_screen_f32(harness.area(), Point::new(265.0, 40.0));
    harness.move_to(at);
    harness.frame();
    harness.hold(Modifiers::LEFT_SHIFT);
    harness.press(Key::A);
    harness.frame();
    harness.hold(Modifiers::NONE);
    assert!(harness.view.adding.is_open());
    assert_golden(&offscreen.settled(&mut harness), "viewport_add_menu");
    harness.press(Key::Escape);
    harness.frame();
    // A right click with the rectangle selected: the Object menu.
    click_at(&mut harness, at, MouseButton::Right);
    assert!(harness.view.context.is_open());
    assert_golden(&offscreen.settled(&mut harness), "viewport_object_menu");
    harness.press(Key::Escape);
    harness.frame();
    gpu.assert_no_validation_errors();
}

#[test]
fn a_key_pressed_right_after_a_drag_reaches_the_canvas() {
    // Shift+A the frame after the release opens the Add menu, whatever the drag was.
    let tools: [&'static dyn Tool; 2] = [&tools::shape::SHAPE_TOOL, &tools::select::SELECT_TOOL];
    for (tool, from) in tools.into_iter().zip([Vec2::ZERO, Vec2::new(0.0, 120.0)]) {
        let mut harness = Harness::new();
        tools::choose(&mut harness.session, tool);
        let from = harness.area().center() - Vec2::new(100.0, 80.0) + from;
        drag_to(&mut harness, from, from + Vec2::new(60.0, 40.0), 2);
        harness.button(MouseButton::Left, false);
        harness.frame();
        harness.hold(Modifiers::LEFT_SHIFT);
        harness.press(Key::A);
        harness.frame();
        harness.hold(Modifiers::NONE);
        assert!(harness.view.adding.is_open(), "{}", tool.id());
    }
}

/// The points of `object`'s path, in document units: its location added to each.
fn drawn_points(harness: &Harness, object: koebi_doc::NodeId) -> Vec<koebi_geom::Anchor> {
    let location = local_of(harness, object).location;
    let path = koebi_doc::ops::path_of(harness.session.document(), object).expect("a path");
    path.subpaths[0]
        .anchors
        .iter()
        .map(|anchor| koebi_geom::Anchor {
            position: anchor.position + location,
            ..*anchor
        })
        .collect()
}

/// Whether two vectors are the same within a thousandth of a document unit.
fn same_vector(a: Option<Vector>, b: Vector) -> bool {
    a.is_some_and(|a| (a - b).length() < 1e-3)
}

#[test]
fn the_curve_tool_places_points_pulls_handles_and_keeps_the_curve_as_one_step() {
    use koebi_core::input::{CursorShape, DrawGlyph};
    use koebi_geom::{HandleKind, Spline};

    let mut harness = Harness::new();
    let center = harness.area().center();
    let (a, b, d) = (
        center + Vec2::new(-120.0, 40.0),
        center + Vec2::new(-40.0, -40.0),
        center + Vec2::new(80.0, 30.0),
    );
    let tip = b + Vec2::new(30.0, 10.0);
    harness.move_to(a);
    harness.frame();
    harness.press(Key::C);
    harness.frame();
    assert_eq!(
        tools::current(&harness.session, harness.capabilities).map(Tool::id),
        Some("curve")
    );
    harness.frame();
    assert_eq!(harness.state.cursor(), CursorShape::Draw(DrawGlyph::Curve));
    // The first click adds the curve to the document at once, as the viewport's gesture.
    click_at(&mut harness, a, MouseButton::Left);
    let objects = path_objects(&harness);
    assert_eq!(objects.len(), 1);
    let object = objects[0];
    assert!(!harness.session.may_edit(crate::operations::APPLICATION));
    assert_eq!(drawn_points(&harness, object).len(), 1);
    // A drag pulls the point's handles, symmetric; a click places a corner.
    drag_to(&mut harness, b, tip, 3);
    harness.button(MouseButton::Left, false);
    harness.frame();
    click_at(&mut harness, d, MouseButton::Left);
    assert_eq!(drawn_points(&harness, object).len(), 3);
    // The pointer stays the tool's while it draws.
    harness.move_to(d + Vec2::new(40.0, 20.0));
    harness.frame();
    harness.frame();
    assert_eq!(harness.state.cursor(), CursorShape::Draw(DrawGlyph::Curve));
    // Enter keeps it: stroked, selected alone and active, one step.
    harness.press(Key::Enter);
    harness.frame();
    let points = drawn_points(&harness, object);
    assert_eq!(points.len(), 3);
    for (point, at) in points.iter().zip([a, b, d]) {
        assert!(same_point(point.position, harness.under(at)), "{point:?}");
    }
    let pulled = harness.under(tip) - harness.under(b);
    assert!(same_vector(points[1].handle_out, pulled));
    assert!(same_vector(points[1].handle_in, -pulled));
    assert_eq!(points[1].kind, HandleKind::Symmetric);
    assert_eq!((points[0].handle_out, points[2].handle_in), (None, None));
    let path = koebi_doc::ops::path_of(harness.session.document(), object).unwrap();
    assert_eq!(path.subpaths[0].spline, Spline::Bezier);
    assert!(!path.subpaths[0].closed);
    // Its origin in the middle of its bounds.
    assert!(same_point(path.contours().bounds().center(), Point::ORIGIN));
    let document = harness.session.document();
    let style = tools::stroked(koebi_doc::session::DefaultStyle::default());
    assert_eq!(koebi_doc::ops::style_of(document, object), Some(style));
    assert_eq!(document.selection().objects(), [object]);
    assert_eq!(document.selection().active(), Some(object));
    assert_eq!(
        document.undo_labels().collect::<Vec<_>>(),
        ["Draw Bézier curve"]
    );
    assert!(harness.session.may_edit(crate::operations::APPLICATION));
    assert!(harness.session.undo().unwrap());
    assert_eq!(path_objects(&harness), Vec::<koebi_doc::NodeId>::new());
}

#[test]
fn backspace_takes_points_away_and_escape_or_the_right_button_take_the_curve_away() {
    let mut harness = Harness::new();
    tools::choose_variant(&mut harness.session, &tools::curve::CURVE_TOOL, 4);
    let center = harness.area().center();
    let points = [
        center + Vec2::new(-90.0, 0.0),
        center + Vec2::new(-30.0, -50.0),
        center + Vec2::new(30.0, 40.0),
    ];
    for at in points {
        click_at(&mut harness, at, MouseButton::Left);
    }
    let object = path_objects(&harness)[0];
    assert_eq!(drawn_points(&harness, object).len(), 3);
    // A poly line takes no handles.
    assert!(
        drawn_points(&harness, object)
            .iter()
            .all(|point| point.handle_out.is_none())
    );
    harness.press(Key::Backspace);
    harness.frame();
    assert_eq!(drawn_points(&harness, object).len(), 2);
    // Escape takes the whole curve away: nothing was done.
    harness.press(Key::Escape);
    harness.frame();
    assert_eq!(path_objects(&harness), Vec::<koebi_doc::NodeId>::new());
    assert_eq!(harness.session.document().undo_labels().count(), 0);
    assert!(harness.session.may_edit(crate::operations::APPLICATION));
    // So does the right button, with Ctrl held too (#417), and the canvas's menu stays closed.
    // With Shift it places the 2D cursor as under any tool, and the curve goes on.
    click_at(&mut harness, points[0], MouseButton::Left);
    click_at(&mut harness, points[1], MouseButton::Left);
    harness.hold(Modifiers::LEFT_SHIFT);
    click_at(&mut harness, points[2], MouseButton::Right);
    let cursor = harness.session.context().cursor.position;
    assert!(same_point(cursor, harness.under(points[2])));
    assert_eq!(path_objects(&harness).len(), 1);
    assert!(harness.view.tools.drag.is_some());
    harness.hold(Modifiers::LEFT_CTRL);
    click_at(&mut harness, points[2], MouseButton::Right);
    harness.hold(Modifiers::NONE);
    assert_eq!(path_objects(&harness), Vec::<koebi_doc::NodeId>::new());
    assert!(!harness.view.context.is_open());
    // Backspace past the first point takes the curve away too.
    click_at(&mut harness, points[0], MouseButton::Left);
    harness.press(Key::Backspace);
    harness.frame();
    assert_eq!(path_objects(&harness), Vec::<koebi_doc::NodeId>::new());
    assert!(harness.view.tools.drag.is_none());
    assert_eq!(harness.session.document().undo_labels().count(), 0);
}

#[test]
fn a_click_on_the_first_point_closes_the_curve_and_a_double_click_ends_it() {
    use koebi_geom::Spline;

    let mut harness = Harness::new();
    tools::choose(&mut harness.session, &tools::curve::CURVE_TOOL);
    let center = harness.area().center();
    let first = center + Vec2::new(-80.0, 30.0);
    for at in [
        first,
        center + Vec2::new(0.0, -60.0),
        center + Vec2::new(80.0, 30.0),
    ] {
        click_at(&mut harness, at, MouseButton::Left);
    }
    // Within reach of the first point, a click closes the curve and keeps it.
    click_at(
        &mut harness,
        first + Vec2::new(5.0, -4.0),
        MouseButton::Left,
    );
    let object = path_objects(&harness)[0];
    let path = koebi_doc::ops::path_of(harness.session.document(), object).unwrap();
    assert!(path.subpaths[0].closed);
    assert_eq!(path.subpaths[0].anchors.len(), 3);
    assert!(harness.view.tools.drag.is_none());
    assert_eq!(
        harness.session.document().undo_labels().last(),
        Some("Draw Bézier curve")
    );
    // A NURBS path: the second press of a double click ends it, the first placed its point.
    tools::choose_variant(&mut harness.session, &tools::curve::CURVE_TOOL, 2);
    let last = center + Vec2::new(60.0, 80.0);
    for at in [center + Vec2::new(-60.0, 80.0), center, last, last] {
        click_at(&mut harness, at, MouseButton::Left);
    }
    let objects = path_objects(&harness);
    assert_eq!(objects.len(), 2);
    let nurbs = objects.into_iter().find(|id| *id != object).unwrap();
    let path = koebi_doc::ops::path_of(harness.session.document(), nurbs).unwrap();
    assert!(matches!(
        path.subpaths[0].spline,
        Spline::Nurbs { order: 4, .. }
    ));
    assert_eq!(path.subpaths[0].anchors.len(), 3);
    assert!(!path.subpaths[0].closed);
    assert_eq!(
        harness.session.document().undo_labels().last(),
        Some("Draw NURBS path")
    );
}

#[test]
fn asymmetric_handles_from_the_palettes_menu_pull_as_mapper_does() {
    let mut harness = Harness::new();
    tools::choose(&mut harness.session, &tools::curve::CURVE_TOOL);
    // The option, from the menu of the Curve tool's variants: six variants, a line, then it.
    let style = harness.style().palette;
    let (_, button) = palette::buttons(harness.area(), (Mode::Object, harness.capabilities), style)
        .nth(3)
        .expect("the Curve tool's button");
    click_at(&mut harness, button.center(), MouseButton::Right);
    choose_in(&mut harness, |view| view.palette.menu_item(), &[7]);
    assert!(tools::option(&harness.session, &tools::curve::ASYMMETRIC));
    harness.press(Key::Escape);
    harness.frame();
    let center = harness.area().center();
    let (a, b) = (
        center + Vec2::new(-90.0, 0.0),
        center + Vec2::new(30.0, 0.0),
    );
    click_at(&mut harness, a, MouseButton::Left);
    drag_to(&mut harness, b, b + Vec2::new(0.0, 60.0), 3);
    harness.button(MouseButton::Left, false);
    harness.frame();
    harness.press(Key::Enter);
    harness.frame();
    let object = path_objects(&harness)[0];
    let points = drawn_points(&harness, object);
    let chord = harness.under(b) - harness.under(a);
    let pulled = harness.under(b + Vec2::new(0.0, 60.0)) - harness.under(b);
    // The handle behind keeps the line of the one pulled, a third of the way back; the point
    // before takes a handle a third of the way toward the new one.
    assert!(same_vector(points[1].handle_out, pulled));
    let behind = pulled.normalized().unwrap() * -(chord.length() / 3.0);
    assert!(same_vector(points[1].handle_in, behind));
    assert!(same_vector(points[0].handle_out, chord / 3.0));
}

#[test]
fn a_point_snaps_to_a_corner_while_drawing() {
    use koebi_doc::session::SnapTargets;

    let (mut harness, rectangle) = with_a_selected_rectangle();
    tools::choose(&mut harness.session, &tools::curve::CURVE_TOOL);
    let snapping = &mut harness.session.context_mut().snapping;
    snapping.enabled = true;
    snapping.targets = SnapTargets::VERTEX;
    harness.frame();
    let corner = shape_bounds(&mut harness, rectangle).min;
    let near = harness.view.to_screen_f32(harness.area(), corner) + Vec2::new(4.0, -3.0);
    let middle = harness.area().center();
    click_at(&mut harness, middle, MouseButton::Left);
    click_at(&mut harness, near, MouseButton::Left);
    harness.press(Key::Enter);
    harness.frame();
    let curve = path_objects(&harness)
        .into_iter()
        .find(|id| *id != rectangle)
        .expect("a curve");
    let points = drawn_points(&harness, curve);
    assert!(same_point(points[1].position, corner), "{points:?}");
    // Ctrl inverts the magnet: the point lands where the pointer is.
    click_at(&mut harness, middle, MouseButton::Left);
    harness.hold(Modifiers::LEFT_CTRL);
    click_at(&mut harness, near, MouseButton::Left);
    harness.hold(Modifiers::NONE);
    harness.press(Key::Enter);
    harness.frame();
    let last = *harness
        .session
        .document()
        .selection()
        .objects()
        .last()
        .unwrap();
    let points = drawn_points(&harness, last);
    assert!(same_point(points[1].position, harness.under(near)));
}

#[test]
fn circles_are_drawn_across_a_box_and_stroked() {
    use koebi_geom::Spline;

    let mut harness = Harness::new();
    tools::choose_variant(&mut harness.session, &tools::curve::CURVE_TOOL, 1);
    let from = harness.area().center();
    harness.hold(Modifiers::LEFT_SHIFT);
    drag_to(&mut harness, from, from + Vec2::new(60.0, 40.0), 3);
    harness.button(MouseButton::Left, false);
    harness.frame();
    harness.hold(Modifiers::NONE);
    let object = path_objects(&harness)[0];
    let path = koebi_doc::ops::path_of(harness.session.document(), object).unwrap();
    assert_eq!(path.subpaths[0].anchors.len(), 4);
    assert!(path.subpaths[0].closed);
    let style = koebi_doc::ops::style_of(harness.session.document(), object).unwrap();
    assert_eq!(style.fill, None);
    assert!(style.stroke.is_some());
    // A NURBS circle, its preset from a click.
    tools::choose_variant(&mut harness.session, &tools::curve::CURVE_TOOL, 3);
    click_at(
        &mut harness,
        from + Vec2::new(-150.0, 0.0),
        MouseButton::Left,
    );
    let objects = path_objects(&harness);
    let nurbs = objects.into_iter().find(|id| *id != object).unwrap();
    let path = koebi_doc::ops::path_of(harness.session.document(), nurbs).unwrap();
    assert!(matches!(path.subpaths[0].spline, Spline::Nurbs { .. }));
    assert_eq!(
        harness.session.document().undo_labels().collect::<Vec<_>>(),
        ["Add Bézier circle", "Add NURBS circle"]
    );
}

#[test]
fn the_canvas_pans_while_drawing_and_choosing_another_tool_keeps_the_curve() {
    let mut harness = Harness::new();
    tools::choose_variant(&mut harness.session, &tools::curve::CURVE_TOOL, 4);
    let center = harness.area().center();
    click_at(&mut harness, center, MouseButton::Left);
    click_at(
        &mut harness,
        center + Vec2::new(60.0, 0.0),
        MouseButton::Left,
    );
    // The wheel zooms between clicks, the curve still drawn.
    let camera = harness.view.camera;
    harness.wheel(Vec2::new(0.0, 3.0));
    harness.frame();
    assert_ne!(harness.view.camera, camera);
    assert!(matches!(harness.view.tools.drag, Some(tools::Drag::Pen(_))));
    // Shift+A opens nothing meanwhile.
    harness.hold(Modifiers::LEFT_SHIFT);
    harness.press(Key::A);
    harness.frame();
    harness.hold(Modifiers::NONE);
    assert!(!harness.view.adding.is_open());
    // The Select tool, from the palette: the curve is kept.
    let style = harness.style().palette;
    let (_, button) = palette::buttons(harness.area(), (Mode::Object, harness.capabilities), style)
        .next()
        .expect("the Select tool's button");
    click_at(&mut harness, button.center(), MouseButton::Left);
    harness.frame();
    let object = path_objects(&harness)[0];
    assert_eq!(drawn_points(&harness, object).len(), 2);
    assert_eq!(harness.session.document().selection().objects(), [object]);
    assert_eq!(
        harness.session.document().undo_labels().collect::<Vec<_>>(),
        ["Draw poly line"]
    );
}

#[test]
fn the_pens_rubber_band_golden() {
    let Some(gpu) = koebi_testkit::gpu_or_skip("the_pens_rubber_band_golden") else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let mut harness = Harness::sized(Vec2::new(480.0, 320.0));
    let mut evaluator = koebi_doc::eval::Evaluator::new();
    tools::choose(&mut harness.session, &tools::curve::CURVE_TOOL);
    let screen = |harness: &Harness, x: f64, y: f64| {
        harness.view.to_screen_f32(harness.area(), Point::new(x, y))
    };
    // A Bézier curve: a corner, a point whose handles were pulled, the band to the pointer.
    let start = screen(&harness, 50.0, 120.0);
    click_at(&mut harness, start, MouseButton::Left);
    let pulled = screen(&harness, 100.0, 60.0);
    drag_to(&mut harness, pulled, pulled + Vec2::new(50.0, 0.0), 3);
    harness.button(MouseButton::Left, false);
    harness.frame();
    harness.move_to(screen(&harness, 160.0, 130.0));
    harness.frame();
    offscreen.pages = evaluator.programs(harness.session.document()).to_vec();
    assert_golden(&offscreen.settled(&mut harness), "viewport_pen_bezier");
    harness.press(Key::Escape);
    harness.frame();
    // A NURBS path: its control lines, and the ring of the first point a click would close
    // the curve on.
    tools::choose_variant(&mut harness.session, &tools::curve::CURVE_TOOL, 2);
    for (x, y) in [(60.0, 150.0), (90.0, 50.0), (150.0, 60.0), (170.0, 150.0)] {
        let at = screen(&harness, x, y);
        click_at(&mut harness, at, MouseButton::Left);
    }
    harness.move_to(screen(&harness, 60.0, 150.0) + Vec2::new(4.0, 3.0));
    harness.frame();
    offscreen.pages = evaluator.programs(harness.session.document()).to_vec();
    assert_golden(&offscreen.settled(&mut harness), "viewport_pen_nurbs");
    harness.press(Key::Escape);
    harness.frame();
    // The Curve tool's variants, then its option, on.
    tools::set_option(&mut harness.session, &tools::curve::ASYMMETRIC, true);
    let style = harness.style().palette;
    let (_, button) = palette::buttons(harness.area(), (Mode::Object, harness.capabilities), style)
        .nth(3)
        .expect("the Curve tool's button");
    click_at(&mut harness, button.center(), MouseButton::Right);
    offscreen.pages = evaluator.programs(harness.session.document()).to_vec();
    assert_golden(&offscreen.settled(&mut harness), "viewport_curve_variants");
    harness.press(Key::Escape);
    harness.frame();
    gpu.assert_no_validation_errors();
}

/// Draws by hand through `points`, a frame each: the button pressed on the first, released on
/// the last.
fn draw_by_hand(harness: &mut Harness, points: &[Vec2]) {
    harness.move_to(points[0]);
    harness.frame();
    harness.button(MouseButton::Left, true);
    harness.frame();
    for &at in &points[1..] {
        harness.move_to(at);
        harness.frame();
    }
    harness.button(MouseButton::Left, false);
    harness.frame();
}

/// `count + 1` points along the arc of `radius` around `center` on screen, from the angle `from`
/// to `to` (radians, clockwise on screen). The same to the last bit on every platform
/// ([`cos_sin`]): a drawing by hand is sampled and fitted the same way everywhere.
fn arc(center: Vec2, radius: f32, (from, to): (f32, f32), count: u16) -> Vec<Vec2> {
    let (from, to) = (f64::from(from), f64::from(to));
    (0..=count)
        .map(|step| {
            let (cos, sin) = cos_sin(from + (to - from) * f64::from(step) / f64::from(count));
            #[allow(
                clippy::cast_possible_truncation,
                reason = "a point on the screen, in its own precision"
            )]
            let direction = Vec2::new(cos as f32, sin as f32);
            center + direction * radius
        })
        .collect()
}

/// The cosine and the sine of `angle` (radians, a turn or two at most), summed from their
/// series: operations rounded the same way on every platform, where the platform's own `cos`
/// and `sin` may differ in their last bit.
fn cos_sin(angle: f64) -> (f64, f64) {
    let (mut cos, mut sin) = (0.0, 0.0);
    // angle^k / k!
    let mut term = 1.0;
    for k in 0..48_u8 {
        match k % 4 {
            0 => cos += term,
            1 => sin += term,
            2 => cos -= term,
            _ => sin -= term,
        }
        term *= angle / f64::from(k + 1);
    }
    (cos, sin)
}

#[test]
fn shift_traces_the_pen_along_a_curve_and_a_click_keeps_the_part_traced() {
    let mut harness = Harness::new();
    // A 100 × 60 rectangle centered on (150, 100): its right side runs from (200, 70) down to
    // (200, 130), its bottom side on y = 130.
    let (mut document, page) = koebi_doc::ops::new_document().unwrap();
    let rectangle = koebi_doc::ops::add_shape(
        &mut document,
        page.stack,
        koebi_doc::ops::Shape::Rectangle(Vector::new(100.0, 60.0)),
    )
    .unwrap();
    koebi_doc::ops::set_location(&mut document, rectangle, Vector::new(150.0, 100.0)).unwrap();
    document.reset_history();
    harness.session = Session::new(document);
    tools::choose_variant(&mut harness.session, &tools::curve::CURVE_TOOL, 0);
    harness.frame();
    let screen = |harness: &Harness, x: f64, y: f64| {
        harness.view.to_screen_f32(harness.area(), Point::new(x, y))
    };
    // Without Shift, nothing is aimed at.
    let near = screen(&harness, 200.0, 90.0) + Vec2::new(6.0, 0.0);
    harness.move_to(near);
    harness.frame();
    assert_eq!(harness.view.tools.aimed, None);
    // With Shift, before the first point: the side's point nearest the pointer.
    harness.hold(Modifiers::LEFT_SHIFT);
    harness.frame();
    let aimed = harness
        .view
        .tools
        .aimed
        .clone()
        .expect("a point of the side");
    assert!(same_point(
        aimed.point,
        Point::new(200.0, harness.under(near).y)
    ));
    // Farther than the reach (24 px): nothing.
    harness.move_to(near + Vec2::new(30.0, 0.0));
    harness.frame();
    assert_eq!(harness.view.tools.aimed, None);
    // A click on it: the first point on the side, locked onto the rectangle.
    click_at(&mut harness, near, MouseButton::Left);
    // Down past the corner and along under the bottom side: the trace follows the outline.
    for (x, y) in [
        (215.0, 120.0),
        (215.0, 140.0),
        (190.0, 150.0),
        (170.0, 160.0),
    ] {
        harness.move_to(screen(&harness, x, y));
        harness.frame();
    }
    // A click keeps the part traced: the corner, and where the pointer projects on the bottom.
    let below = screen(&harness, 170.0, 160.0);
    click_at(&mut harness, below, MouseButton::Left);
    // Shift released, a click places a point as usual; Enter keeps the curve.
    harness.hold(Modifiers::NONE);
    let plain = screen(&harness, 120.0, 180.0);
    click_at(&mut harness, plain, MouseButton::Left);
    harness.press(Key::Enter);
    harness.frame();
    let objects: Vec<_> = path_objects(&harness)
        .into_iter()
        .filter(|object| *object != rectangle)
        .collect();
    let [curve] = objects[..] else {
        panic!("one curve drawn: {objects:?}");
    };
    let anchors = drawn_points(&harness, curve);
    let positions: Vec<Point> = anchors.iter().map(|anchor| anchor.position).collect();
    let want = [
        Point::new(200.0, harness.under(near).y),
        Point::new(200.0, 130.0),
        Point::new(harness.under(below).x, 130.0),
        harness.under(plain),
    ];
    assert_eq!(positions.len(), want.len(), "{positions:?}");
    for (got, want) in positions.iter().zip(want) {
        assert!(same_point(*got, want), "{positions:?}");
    }
    // The rectangle's straight sides, kept exactly: corners without handles.
    assert!(
        anchors
            .iter()
            .all(|anchor| anchor.kind == koebi_geom::HandleKind::Corner
                && anchor.handle_in.is_none()
                && anchor.handle_out.is_none())
    );
    assert_eq!(
        harness.session.document().undo_labels().collect::<Vec<_>>(),
        ["Draw Bézier curve"]
    );
}

#[test]
fn a_curve_drawn_by_hand_is_fitted_within_the_tolerance_and_kept_as_one_step() {
    use koebi_core::input::{CursorShape, DrawGlyph};

    let mut harness = Harness::new();
    tools::choose_variant(
        &mut harness.session,
        &tools::curve::CURVE_TOOL,
        tools::curve::FREE,
    );
    let center = harness.area().center();
    harness.move_to(center);
    harness.frame();
    harness.frame();
    assert_eq!(
        harness.state.cursor(),
        CursorShape::Draw(DrawGlyph::Freehand)
    );
    // Half a circle, a point every 3 pixels; then a straight line on from its end, a corner.
    let mut points = arc(center, 100.0, (core::f32::consts::PI, 0.0), 105);
    let end = points[points.len() - 1];
    points.extend((1..=20_u8).map(|step| end + Vec2::new(0.0, 3.0 * f32::from(step))));
    draw_by_hand(&mut harness, &points);
    let objects = path_objects(&harness);
    assert_eq!(objects.len(), 1);
    let object = objects[0];
    // A few cubics, a corner where the line turns, every point within the tolerance.
    let anchors = drawn_points(&harness, object);
    assert!((3..=8).contains(&anchors.len()), "{anchors:#?}");
    let corners: Vec<_> = anchors
        .iter()
        .filter(|anchor| anchor.kind == koebi_geom::HandleKind::Corner)
        .collect();
    assert_eq!(corners.len(), 3, "the ends and the turn: {anchors:#?}");
    assert!(same_point(corners[1].position, harness.under(end)));
    let location = local_of(&harness, object).location;
    let path = koebi_doc::ops::path_of(harness.session.document(), object).unwrap();
    let contours = path.contours();
    let unit = (harness.under(center + Vec2::new(1.0, 0.0)) - harness.under(center)).length();
    let tolerance = f64::from(harness.style().pen.freehand_tolerance) * unit;
    for &at in &points {
        let distance = contours.distance(harness.under(at) - location);
        assert!(
            distance <= tolerance * 1.001,
            "{at:?}: {distance} > {tolerance}"
        );
    }
    // Open, stroked, its origin in the middle of its bounds, selected alone: one step.
    assert!(!path.subpaths[0].closed);
    assert!(same_point(contours.bounds().center(), Point::ORIGIN));
    let document = harness.session.document();
    let style = tools::stroked(koebi_doc::session::DefaultStyle::default());
    assert_eq!(koebi_doc::ops::style_of(document, object), Some(style));
    assert_eq!(document.selection().objects(), [object]);
    assert_eq!(
        document.undo_labels().collect::<Vec<_>>(),
        ["Draw free curve"]
    );
    assert!(harness.session.may_edit(crate::operations::APPLICATION));
}

#[test]
fn a_curve_drawn_by_hand_back_to_its_start_closes_and_a_click_or_escape_draw_nothing() {
    let mut harness = Harness::new();
    tools::choose_variant(
        &mut harness.session,
        &tools::curve::CURVE_TOOL,
        tools::curve::FREE,
    );
    let center = harness.area().center();
    // Around a circle and back where it started: closed, smooth all round.
    let around = arc(center, 80.0, (0.0, core::f32::consts::TAU), 160);
    draw_by_hand(&mut harness, &around);
    let object = path_objects(&harness)[0];
    let path = koebi_doc::ops::path_of(harness.session.document(), object).unwrap();
    assert!(path.subpaths[0].closed);
    assert!(
        path.subpaths[0]
            .anchors
            .iter()
            .all(|anchor| anchor.kind == koebi_geom::HandleKind::Smooth)
    );
    // A click draws nothing.
    click_at(
        &mut harness,
        center + Vec2::new(150.0, 0.0),
        MouseButton::Left,
    );
    assert_eq!(path_objects(&harness), [object]);
    // Escape takes the curve being drawn away; the release then does nothing.
    drag_to(
        &mut harness,
        center + Vec2::new(150.0, 0.0),
        center + Vec2::new(200.0, 60.0),
        5,
    );
    assert_eq!(path_objects(&harness).len(), 2);
    harness.press(Key::Escape);
    harness.frame();
    assert_eq!(path_objects(&harness), [object]);
    harness.button(MouseButton::Left, false);
    harness.frame();
    assert_eq!(path_objects(&harness), [object]);
    assert_eq!(
        harness.session.document().undo_labels().collect::<Vec<_>>(),
        ["Draw free curve"]
    );
}

#[test]
fn the_add_menus_free_shape_is_drawn_point_by_point_closed_and_filled() {
    let mut harness = Harness::new();
    let center = harness.area().center();
    harness.move_to(center);
    harness.frame();
    // Shift+A, Shapes ▸ Free: the Shape tool's Free variant, nothing added.
    harness.hold(Modifiers::LEFT_SHIFT);
    harness.press(Key::A);
    harness.frame();
    harness.hold(Modifiers::NONE);
    choose_in(&mut harness, |view| view.adding.highlighted(), &[4]);
    assert_eq!(
        tools::current(&harness.session, harness.capabilities).map(Tool::id),
        Some("shape")
    );
    assert_eq!(
        harness.session.context().tools.variant("shape"),
        Some("free")
    );
    assert_eq!(path_objects(&harness).len(), 0);
    // Three clicks: an area, closed from its second point on.
    let corners = [
        center + Vec2::new(-80.0, 40.0),
        center + Vec2::new(0.0, -60.0),
        center + Vec2::new(80.0, 40.0),
    ];
    click_at(&mut harness, corners[0], MouseButton::Left);
    click_at(&mut harness, corners[1], MouseButton::Left);
    let object = path_objects(&harness)[0];
    let closed = |harness: &Harness| {
        koebi_doc::ops::path_of(harness.session.document(), object)
            .unwrap()
            .subpaths[0]
            .closed
    };
    assert!(closed(&harness));
    click_at(&mut harness, corners[2], MouseButton::Left);
    // Enter keeps it, filled and stroked as new objects are, one step.
    harness.press(Key::Enter);
    harness.frame();
    let points = drawn_points(&harness, object);
    assert_eq!(points.len(), 3);
    for (point, at) in points.iter().zip(corners) {
        assert!(same_point(point.position, harness.under(at)), "{point:?}");
    }
    assert!(closed(&harness));
    let document = harness.session.document();
    assert_eq!(
        koebi_doc::ops::style_of(document, object),
        Some(koebi_doc::session::DefaultStyle::default())
    );
    assert_eq!(document.selection().objects(), [object]);
    assert_eq!(
        document.undo_labels().collect::<Vec<_>>(),
        ["Draw free shape"]
    );
    // Shift+A, Curves ▸ Free: the Curve tool's Free variant.
    harness.hold(Modifiers::LEFT_SHIFT);
    harness.press(Key::A);
    harness.frame();
    harness.hold(Modifiers::NONE);
    choose_in(&mut harness, |view| view.adding.highlighted(), &[11]);
    assert_eq!(
        tools::current(&harness.session, harness.capabilities).map(Tool::id),
        Some("curve")
    );
    assert_eq!(
        harness.session.context().tools.variant("curve"),
        Some("free")
    );
}

#[test]
fn free_shapes_and_curves_drawn_by_hand_golden() {
    let Some(gpu) = koebi_testkit::gpu_or_skip("free_shapes_and_curves_drawn_by_hand_golden")
    else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let mut harness = Harness::sized(Vec2::new(480.0, 320.0));
    let mut evaluator = koebi_doc::eval::Evaluator::new();
    let screen = |harness: &Harness, x: f64, y: f64| {
        harness.view.to_screen_f32(harness.area(), Point::new(x, y))
    };
    // A free shape: filled, closed, the band on to the pointer and back to the first point.
    tools::choose_variant(
        &mut harness.session,
        &tools::shape::SHAPE_TOOL,
        tools::shape::FREE,
    );
    for (x, y) in [(50.0, 140.0), (90.0, 50.0)] {
        let at = screen(&harness, x, y);
        click_at(&mut harness, at, MouseButton::Left);
    }
    let pulled = screen(&harness, 160.0, 70.0);
    drag_to(&mut harness, pulled, pulled + Vec2::new(10.0, 40.0), 3);
    harness.button(MouseButton::Left, false);
    harness.frame();
    harness.move_to(screen(&harness, 150.0, 150.0));
    harness.frame();
    offscreen.pages = evaluator.programs(harness.session.document()).to_vec();
    assert_golden(&offscreen.settled(&mut harness), "viewport_pen_area");
    harness.press(Key::Escape);
    harness.frame();
    // A curve drawn by hand, held where it started: the ring says the release would close it.
    tools::choose_variant(
        &mut harness.session,
        &tools::curve::CURVE_TOOL,
        tools::curve::FREE,
    );
    let center = screen(&harness, 120.0, 100.0);
    let around = arc(center, 90.0, (0.0, core::f32::consts::TAU * 0.99), 120);
    harness.move_to(around[0]);
    harness.frame();
    harness.button(MouseButton::Left, true);
    harness.frame();
    for &at in &around[1..] {
        harness.move_to(at);
        harness.frame();
    }
    offscreen.pages = evaluator.programs(harness.session.document()).to_vec();
    assert_golden(&offscreen.settled(&mut harness), "viewport_freehand");
    harness.press(Key::Escape);
    harness.frame();
    harness.button(MouseButton::Left, false);
    harness.frame();
    gpu.assert_no_validation_errors();
}

#[test]
fn a_curve_traced_along_another_golden() {
    let Some(gpu) = koebi_testkit::gpu_or_skip("a_curve_traced_along_another_golden") else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let mut harness = Harness::sized(Vec2::new(480.0, 320.0));
    // An ellipse, and a rectangle beside it.
    let (mut document, page) = koebi_doc::ops::new_document().unwrap();
    for (shape, location) in [
        (
            koebi_doc::ops::Shape::Ellipse(Vector::new(50.0, 35.0)),
            Vector::new(110.0, 100.0),
        ),
        (
            koebi_doc::ops::Shape::Rectangle(Vector::new(60.0, 50.0)),
            Vector::new(220.0, 110.0),
        ),
    ] {
        let object = koebi_doc::ops::add_shape(&mut document, page.stack, shape).unwrap();
        koebi_doc::ops::set_location(&mut document, object, location).unwrap();
    }
    document.reset_history();
    harness.session = Session::new(document);
    tools::choose_variant(&mut harness.session, &tools::curve::CURVE_TOOL, 0);
    harness.frame();
    let screen = |harness: &Harness, x: f64, y: f64| {
        harness.view.to_screen_f32(harness.area(), Point::new(x, y))
    };
    // A point placed, then Shift: locked onto the ellipse at its right, traced down round it,
    // the part traced and the diamond where it ends.
    let first = screen(&harness, 170.0, 40.0);
    click_at(&mut harness, first, MouseButton::Left);
    harness.hold(Modifiers::LEFT_SHIFT);
    let right = screen(&harness, 166.0, 100.0);
    click_at(&mut harness, right, MouseButton::Left);
    for (x, y) in [(170.0, 120.0), (150.0, 145.0), (110.0, 150.0)] {
        harness.move_to(screen(&harness, x, y));
        harness.frame();
    }
    let mut evaluator = koebi_doc::eval::Evaluator::new();
    offscreen.pages = evaluator.programs(harness.session.document()).to_vec();
    assert_golden(&offscreen.settled(&mut harness), "viewport_follow");
    // Shift released, the pointer near the rectangle: no trace, no diamond. Shift again: the
    // diamond on the rectangle's side.
    harness.hold(Modifiers::NONE);
    harness.move_to(screen(&harness, 256.0, 95.0));
    harness.frame();
    harness.hold(Modifiers::LEFT_SHIFT);
    harness.frame();
    offscreen.pages = evaluator.programs(harness.session.document()).to_vec();
    assert_golden(&offscreen.settled(&mut harness), "viewport_follow_aim");
    harness.press(Key::Escape);
    harness.frame();
    harness.hold(Modifiers::NONE);
    gpu.assert_no_validation_errors();
}

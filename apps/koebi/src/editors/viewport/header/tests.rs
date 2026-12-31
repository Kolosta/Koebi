//! Tests of the Viewport's header: each control by the pointer and the menus' keys, the chips'
//! one undo step, steady frames, and golden images of the header and its menus.

use koebi_core::{Color, Extent, Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_doc::marks::MarkShape;
use koebi_doc::ops::{self, Shape};
use koebi_doc::session::{ElementMode, Orientation, Pivot, SnapAffect, SnapBase, SnapTargets};
use koebi_doc::{Mode, NodeId, Selection, Session};
use koebi_geom::{Point, Vector};
use koebi_render::{RectPrimitive, Scene};
use koebi_text::Fonts;
use koebi_ui::{
    BarLayout, Input, MENU_CHOOSE, MENU_CLOSE, MENU_NEXT, Styles, Ui, UiState, WidgetId,
};
use koebi_workspace::EditorId;

use super::super::{Units, View, top_bar};
use super::{Edited, Rects, owner};
use crate::document::DocumentState;
use crate::modules::Capabilities;

/// The viewport.
fn editor() -> EditorId {
    EditorId::from_saved(1)
}

/// A viewport's header in the top bar of a window, its input one frame at a time, over a
/// document of two squares and a curve.
struct Harness {
    design: DesignSystem,
    styles: Styles,
    state: UiState,
    input: Input,
    view: View,
    document: DocumentState,
    window: Rect,
    /// The squares: the first at (20, 20), the second at (120, 60).
    squares: [NodeId; 2],
    /// A curve, which Edit mode edits.
    curve: NodeId,
    /// What the document's module offers: the core's unless a test says otherwise.
    capabilities: Capabilities,
}

impl Harness {
    fn new() -> Self {
        Self::sized(Vec2::new(720.0, 480.0))
    }

    fn sized(size: Vec2) -> Self {
        let design = DesignSystem::new(&koebi_tokens::KOEBI).expect("Koebi's schema is valid");
        let mut state = UiState::new();
        state.set_fonts(Fonts::with_embedded());
        let (mut document, page) = ops::new_document().unwrap();
        let square = Shape::Rectangle(Vector::new(40.0, 30.0));
        let squares = [(20.0, 20.0), (120.0, 60.0)].map(|(x, y)| {
            let object = ops::add_shape(&mut document, page.stack, square.clone()).unwrap();
            ops::set_location(&mut document, object, Vector::new(x, y)).unwrap();
            object
        });
        let line = koebi_geom::Path {
            subpaths: vec![koebi_geom::Subpath {
                anchors: vec![
                    koebi_geom::Anchor::corner(Point::new(0.0, 100.0)),
                    koebi_geom::Anchor::corner(Point::new(60.0, 120.0)),
                ],
                closed: false,
                spline: koebi_geom::Spline::Bezier,
            }],
        };
        let curve = ops::add_shape(&mut document, page.stack, Shape::Path(line)).unwrap();
        let mut shown = DocumentState::new();
        shown.session_mut().replace(document);
        let mut harness = Self {
            styles: Styles::resolve(&design),
            design,
            state,
            input: Input::new(),
            view: View::default(),
            document: shown,
            window: Rect::from_origin_size(Vec2::ZERO, size),
            squares,
            curve,
            capabilities: Capabilities::CORE,
        };
        harness.frame();
        harness
    }

    fn session(&mut self) -> &mut Session {
        self.document.session_mut()
    }

    /// Selects `objects`, the last one active.
    fn select(&mut self, objects: &[NodeId]) {
        let mut selection = Selection::default();
        for object in objects {
            selection.select(*object);
        }
        selection.set_active(objects.last().copied());
        self.session().select(owner(editor()), selection).unwrap();
        self.frame();
    }

    /// The top bar, as the workspace draws it.
    fn bar(&self) -> Rect {
        let height = self.styles.workspace.top_bar_height;
        Rect::from_origin_size(Vec2::ZERO, Vec2::new(self.window.width(), height))
    }

    fn frame(&mut self) -> Scene {
        let mut scene = Scene::new();
        self.frame_into(&mut scene);
        scene
    }

    fn frame_into(&mut self, scene: &mut Scene) {
        scene.clear();
        self.state.set_window(self.window);
        let bar = self.bar();
        {
            let mut ui = Ui::new(scene, &self.styles, &self.input, &mut self.state);
            let style = self.styles.workspace;
            ui.scene()
                .push_rect(&RectPrimitive::new(bar, style.top_bar));
            let items = Rect::from_min_max(
                bar.min + Vec2::splat(style.top_bar_padding),
                bar.max - Vec2::splat(style.top_bar_padding),
            );
            let mut layout = BarLayout::new(items, style.top_bar_gap);
            let edited = Edited {
                editor: editor(),
                document: &mut self.document,
                design: &self.design,
                window: self.window,
                capabilities: self.capabilities,
            };
            top_bar(
                &mut ui,
                WidgetId::new("viewport"),
                &mut self.view,
                &mut layout,
                edited,
            );
        }
        self.input.end_frame();
    }

    /// A click at `at`: the pointer there, the button down, then up, a frame each.
    fn click(&mut self, at: Vec2) {
        self.input.pointer_moved(at);
        self.frame();
        self.input.primary_button(true, at);
        self.frame();
        self.input.primary_button(false, at);
        self.frame();
    }

    /// Chooses the `index`th item that can be chosen of the open menu, by its keys.
    fn choose(&mut self, index: usize) {
        for _ in 0..=index {
            self.input.trigger(&MENU_NEXT);
            self.frame();
        }
        self.input.trigger(&MENU_CHOOSE);
        self.frame();
    }

    /// Closes the open menu or popup with Escape.
    fn close(&mut self) {
        self.input.trigger(&MENU_CLOSE);
        self.frame();
    }

    fn rects(&self) -> Rects {
        self.view.header.rects
    }

    /// Rows of popups: their height and the gap between them.
    fn rows(&self) -> (f32, f32) {
        (
            self.styles.button.height,
            self.styles.property_group.row_gap,
        )
    }

    /// The middle of row `row` of the open popup.
    fn popup_row(&self, row: usize) -> Vec2 {
        let (height, gap) = self.rows();
        let popup = self.rects().popup;
        #[allow(clippy::cast_precision_loss, reason = "a few rows")]
        let y = popup.min.y + (height + gap) * row as f32 + height * 0.5;
        Vec2::new(popup.center().x, y)
    }

    /// The start of the `row`th row of the open popup from its bottom.
    fn popup_row_from_bottom(&self, row: usize) -> Vec2 {
        let (height, gap) = self.rows();
        let popup = self.rects().popup;
        #[allow(clippy::cast_precision_loss, reason = "a few rows")]
        let y = popup.max.y - (height + gap) * row as f32 - height * 0.5;
        Vec2::new(popup.min.x + 8.0, y)
    }

    fn style_of(&mut self, object: NodeId) -> koebi_doc::session::DefaultStyle {
        ops::style_of(self.session().document(), object).expect("a path object")
    }
}

#[test]
fn the_mode_dropdown_switches_modes_edit_mode_with_a_path_selected() {
    let mut harness = Harness::new();
    assert_eq!(harness.session().mode(), Mode::Object);
    harness.click(harness.rects().mode.center());
    // Object, then Line Mark: Edit Mode wants a path selected.
    harness.choose(1);
    assert_eq!(harness.session().mode(), Mode::LineMark);
    // Line Mark mode has no chips.
    harness.frame();
    assert_eq!(harness.rects().fill, Rect::ZERO);
    // A square becomes a path on entering, as with Tab (#468); a curve is one already.
    let square = harness.squares[0];
    harness.select(&[square]);
    assert!(ops::path_of(harness.session().document(), square).is_none());
    harness.click(harness.rects().mode.center());
    harness.choose(1);
    assert_eq!(harness.session().mode(), Mode::Edit);
    assert!(ops::path_of(harness.session().document(), square).is_some());
    harness.click(harness.rects().mode.center());
    harness.choose(0);
    assert_eq!(harness.session().mode(), Mode::Object);
    harness.select(&[harness.curve]);
    harness.click(harness.rects().mode.center());
    harness.choose(1);
    assert_eq!(harness.session().mode(), Mode::Edit);
    harness.frame();
    assert!(harness.rects().fill.width() > 0.0);
    harness.click(harness.rects().mode.center());
    harness.choose(0);
    assert_eq!(harness.session().mode(), Mode::Object);
}

#[test]
fn the_mode_dropdown_lists_only_the_modes_the_document_s_module_offers() {
    let mut harness = Harness::new();
    harness.capabilities = Capabilities {
        hidden_modes: &[Mode::Edit],
        ..Capabilities::CORE
    };
    // A curve selected, which Edit mode would edit: Object, then Line Mark.
    harness.select(&[harness.curve]);
    harness.click(harness.rects().mode.center());
    harness.choose(1);
    assert_eq!(harness.session().mode(), Mode::LineMark);
    harness.click(harness.rects().mode.center());
    harness.choose(0);
    assert_eq!(harness.session().mode(), Mode::Object);
}

#[test]
fn the_element_buttons_follow_the_mode_in_edit_mode_and_choose_the_element_mode() {
    let mut harness = Harness::new();
    harness.frame();
    assert_eq!(harness.rects().elements, Rect::ZERO);
    harness.select(&[harness.curve]);
    harness.session().set_mode(Mode::Edit).unwrap();
    harness.frame();
    let rects = harness.rects();
    let elements = rects.elements;
    assert!(
        elements.min.x > rects.mode.max.x && elements.max.x < rects.fill.min.x,
        "{rects:?}"
    );
    // Three square buttons: segments, faces, then points again.
    let side = elements.height();
    let cell = |index: f32| Vec2::new(elements.min.x + side * (index + 0.5), elements.center().y);
    harness.click(cell(1.0));
    assert_eq!(
        harness.session().context().element_mode,
        ElementMode::Segment
    );
    harness.click(cell(2.0));
    assert_eq!(harness.session().context().element_mode, ElementMode::Face);
    harness.click(cell(0.0));
    assert_eq!(harness.session().context().element_mode, ElementMode::Point);
    // Their steady frames allocate nothing.
    let mut scene = Scene::new();
    for _ in 0..5 {
        harness.frame_into(&mut scene);
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame_into(&mut scene));
    assert_eq!(
        count, 0,
        "allocations in a steady frame of Edit mode's header"
    );
}

#[test]
fn the_mark_shape_and_subtract_follow_line_mark_mode_and_choose_the_marks_placed() {
    let mut harness = Harness::new();
    assert_eq!(
        (harness.rects().shape, harness.rects().subtract),
        (Rect::ZERO, Rect::ZERO)
    );
    harness.session().set_mode(Mode::LineMark).unwrap();
    harness.frame();
    let rects = harness.rects();
    assert!(
        rects.mode.max.x < rects.shape.min.x && rects.shape.max.x <= rects.subtract.min.x,
        "{rects:?}"
    );
    // The diamond, third of the shapes; Subtract on, then off.
    harness.click(rects.shape.center());
    harness.choose(2);
    let mark = |harness: &mut Harness| harness.session().context().mark;
    assert_eq!(mark(&mut harness).shape, Some(MarkShape::Diamond));
    harness.click(rects.subtract.center());
    assert!(mark(&mut harness).subtract);
    harness.click(rects.subtract.center());
    assert!(!mark(&mut harness).subtract);
    // An empty mark, the last: Subtract does not apply to it.
    harness.click(rects.shape.center());
    harness.choose(7);
    assert_eq!(mark(&mut harness).shape, None);
    harness.click(rects.subtract.center());
    assert!(!mark(&mut harness).subtract);
    // Their steady frames allocate nothing.
    let mut scene = Scene::new();
    for _ in 0..5 {
        harness.frame_into(&mut scene);
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame_into(&mut scene));
    assert_eq!(
        count, 0,
        "allocations in a steady frame of Line Mark mode's header"
    );
}

#[test]
fn orientation_and_pivot_dropdowns_set_the_edit_context() {
    let mut harness = Harness::new();
    harness.click(harness.rects().orientation.center());
    harness.choose(1);
    assert_eq!(harness.session().context().orientation, Orientation::Local);
    harness.click(harness.rects().orientation.center());
    harness.choose(3);
    assert_eq!(harness.session().context().orientation, Orientation::Cursor);
    harness.click(harness.rects().pivot.center());
    harness.choose(2);
    assert_eq!(harness.session().context().pivot, Pivot::IndividualOrigins);
    harness.click(harness.rects().pivot.center());
    harness.choose(0);
    assert_eq!(harness.session().context().pivot, Pivot::BoundingBoxCenter);
    // They lie in the middle of a wide bar, with snapping.
    let bar = harness.bar();
    let rects = harness.rects();
    let middle = f32::midpoint(rects.orientation.min.x, rects.snapping.max.x);
    assert!((middle - bar.center().x).abs() < 1.0, "{middle}");
}

#[test]
fn the_transforms_follow_the_chips_in_a_narrow_bar() {
    let mut harness = Harness::sized(Vec2::new(420.0, 400.0));
    let rects = harness.rects();
    assert!(rects.orientation.min.x > rects.stroke.max.x, "{rects:?}");
    assert!(rects.snapping.max.x <= rects.overlays.min.x, "{rects:?}");
    harness.frame();
    assert_eq!(harness.rects(), rects);
}

#[test]
fn the_magnet_toggles_and_its_settings_edit_snapping() {
    let mut harness = Harness::new();
    let snapping = harness.rects().snapping;
    let magnet = Vec2::new(
        snapping.min.x + snapping.height() / 2.0,
        snapping.center().y,
    );
    harness.click(magnet);
    assert!(harness.session().context().snapping.enabled);
    harness.click(magnet);
    assert!(!harness.session().context().snapping.enabled);
    // The dropdown: the settings below it.
    let dropdown = Vec2::new(snapping.max.x - 4.0, snapping.center().y);
    harness.click(dropdown);
    let popup = harness.rects().popup;
    assert!(popup.min.y >= snapping.max.y, "{popup:?}");
    // Vertex on, Increment off.
    harness.click(harness.popup_row(3));
    harness.click(harness.popup_row(1));
    assert_eq!(
        harness.session().context().snapping.targets,
        SnapTargets::NONE.with(SnapTargets::VERTEX, true)
    );
    // The base: Median, the third of four.
    let base = harness.popup_row(8);
    harness.click(Vec2::new(popup.min.x + popup.width() * 2.5 / 4.0, base.y));
    assert_eq!(harness.session().context().snapping.base, SnapBase::Median);
    // Scale, the third of three, off.
    let affect = harness.popup_row(10);
    harness.click(Vec2::new(popup.min.x + popup.width() * 2.5 / 3.0, affect.y));
    assert_eq!(
        harness.session().context().snapping.affect,
        SnapAffect::ALL.with(SnapAffect::SCALE, false)
    );
    // The move increment, dragged to the right.
    let field = harness.popup_row(12);
    let at = Vec2::new(popup.min.x + popup.width() / 4.0, field.y);
    harness.input.pointer_moved(at);
    harness.frame();
    harness.input.primary_button(true, at);
    harness.frame();
    for step in 1..=4_u8 {
        // As the window feeds a drag: the position, and the motion a locked pointer reports.
        let to = at + Vec2::new(10.0 * f32::from(step), 0.0);
        harness.input.pointer_moved_by(Vec2::new(10.0, 0.0));
        harness.input.pointer_moved(to);
        harness.frame();
    }
    harness
        .input
        .primary_button(false, at + Vec2::new(40.0, 0.0));
    harness.frame();
    let increment = harness.session().context().snapping.move_increment;
    assert!(increment > 10.0, "{increment}");
    assert!(harness.view.header.snapping.is_open());
    harness.close();
    assert!(!harness.view.header.snapping.is_open());
    assert!(!harness.session().context().snapping.enabled);
}

#[test]
fn the_chips_paint_the_selection_and_new_objects_one_step_per_picker() {
    let mut harness = Harness::new();
    let squares = harness.squares;
    harness.select(&squares);
    let black = Some(koebi_core::LinearRgba::new(0.0, 0.0, 0.0, 1.0));
    assert_eq!(harness.style_of(squares[1]).fill, black);
    // No fill: both squares lose theirs, and so do new objects.
    harness.click(harness.rects().fill.center());
    assert!(harness.rects().popup.width() > 0.0);
    harness.click(harness.popup_row_from_bottom(0));
    for square in squares {
        assert_eq!(harness.style_of(square).fill, None);
    }
    assert_eq!(harness.session().context().style.fill, None);
    harness.close();
    // The stroke chip: they had none; unchecking No stroke paints them with the default.
    harness.click(harness.rects().stroke.center());
    harness.click(harness.popup_row_from_bottom(0));
    let stroke = harness.session().context().style.stroke;
    assert!(stroke.is_some());
    assert_eq!(harness.style_of(squares[0]).stroke, stroke);
    harness.close();
    // Each picker was one step.
    assert_eq!(harness.session().undo(), Ok(true));
    assert_eq!(harness.style_of(squares[0]).stroke, None);
    assert_eq!(harness.session().undo(), Ok(true));
    assert_eq!(harness.style_of(squares[1]).fill, black);
}

/// #482: a plain button showed no chevron, and a button's colors.
#[test]
fn the_overlays_control_is_a_dropdown_like_the_pivot_point_s() {
    let harness = Harness::new();
    let rects = harness.rects();
    // An icon and a chevron each: a button of an icon alone is square.
    assert_eq!(rects.overlays.size(), rects.pivot.size(), "{rects:?}");
    assert!(rects.overlays.width() > rects.overlays.height());
}

#[test]
fn the_overlays_menu_toggles_overlays_rulers_their_unit_and_the_cursor() {
    let mut harness = Harness::new();
    let open = |harness: &mut Harness| harness.click(harness.rects().overlays.center());
    // Grid, the four rulers, their unit, Origins, Relationship Lines, the cursor's three: the
    // options change one after the other in one opening, each a step from the last.
    open(&mut harness);
    harness.choose(4);
    assert_eq!(harness.view.rulers, [true, true, false, true]);
    // The unit's submenu: Follow Document, Metric, Imperial.
    harness.choose(0);
    harness.choose(1);
    assert_eq!(harness.view.units, Units::Imperial);
    harness.choose(0);
    assert_eq!(harness.view.units, Units::Typographic);
    // Out of the submenu, the root open still.
    harness.close();
    harness.choose(0);
    assert!(!harness.view.overlays.origins);
    harness.choose(0);
    assert!(!harness.view.overlays.relations);
    harness.choose(0);
    assert!(!harness.view.overlays.cursor);
    assert!(harness.view.header.overlays.is_open());
    harness.close();
    // Reset to Origin, then Move to Selection: the squares' median origin.
    crate::cursor_2d::place(harness.session(), Point::new(5.0, 7.0));
    harness.session().context_mut().cursor.rotation = 1.0;
    open(&mut harness);
    harness.choose(9);
    let cursor = harness.session().context().cursor;
    assert_eq!((cursor.position, cursor.rotation), (Point::ORIGIN, 0.0));
    let squares = harness.squares;
    harness.select(&squares);
    open(&mut harness);
    harness.choose(10);
    assert_eq!(
        harness.session().context().cursor.position,
        Point::new(70.0, 40.0)
    );
    open(&mut harness);
    harness.choose(0);
    assert!(!harness.view.overlays.grid);
}

#[test]
fn the_cursor_moves_to_the_selection_only_when_the_mode_selects_something_it_can_go_to() {
    let mut harness = Harness::new();
    // A path is selected, but none of the points Edit mode selects.
    harness.select(&[harness.curve]);
    harness.session().set_mode(Mode::Edit).unwrap();
    harness.frame();
    harness.click(harness.rects().overlays.center());
    // Past Reset to Origin, the disabled item is skipped: the first one is chosen instead.
    harness.choose(10);
    assert!(harness.view.header.overlays.is_open());
    assert!(!harness.view.overlays.grid);
}

#[test]
fn steady_frames_of_the_header_allocate_nothing() {
    let mut harness = Harness::new();
    let squares = harness.squares;
    harness.select(&squares);
    let rects = harness.rects();
    let snapping = Vec2::new(rects.snapping.max.x - 4.0, rects.snapping.center().y);
    let opened = [
        ("closed", None),
        ("the mode menu", Some(rects.mode.center())),
        ("the fill picker", Some(rects.fill.center())),
        ("the stroke picker", Some(rects.stroke.center())),
        ("the orientation menu", Some(rects.orientation.center())),
        ("the pivot menu", Some(rects.pivot.center())),
        ("the snapping settings", Some(snapping)),
        ("the overlays menu", Some(rects.overlays.center())),
    ];
    let mut scene = Scene::new();
    let mut failures = Vec::new();
    for (name, control) in opened {
        if let Some(control) = control {
            harness.click(control);
        }
        for _ in 0..5 {
            harness.frame_into(&mut scene);
        }
        let (count, ()) = koebi_testkit::allocations(|| harness.frame_into(&mut scene));
        if count > 0 {
            failures.push(format!("{name}: {count}"));
        }
        if control.is_some() {
            harness.close();
        }
    }
    // Line Mark mode's shapes.
    harness.session().set_mode(Mode::LineMark).unwrap();
    harness.frame();
    harness.click(harness.rects().shape.center());
    for _ in 0..5 {
        harness.frame_into(&mut scene);
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame_into(&mut scene));
    if count > 0 {
        failures.push(format!("the mark shape menu: {count}"));
    }
    assert!(failures.is_empty(), "allocations: {failures:#?}");
}

/// Renders the header's frames offscreen.
struct Offscreen<'a> {
    gpu: &'a koebi_testkit::HeadlessGpu,
    renderer: koebi_render::Renderer2D,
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
        Self { gpu, renderer }
    }

    /// A frame of `harness`, the top `height` pixels of its window.
    fn render(&mut self, harness: &mut Harness, height: f32) -> koebi_testkit::Image {
        let mut scene = harness.frame();
        let canvas: Color = harness
            .design
            .get(koebi_tokens::component::VIEWPORT_CANVAS_BACKGROUND);
        scene.set_clear_color(canvas);
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the window's size in pixels"
        )]
        let extent = Extent::new(harness.window.width() as u32, height as u32);
        let Self { gpu, renderer } = self;
        gpu.render_offscreen(extent, Self::FORMAT, |encoder, target| {
            renderer
                .render(encoder, target, &scene, 0, 1.0)
                .expect("the frame rendered");
        })
        .expect("offscreen rendering")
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
fn the_header_in_each_mode_and_its_menus_golden() {
    let Some(gpu) = koebi_testkit::gpu_or_skip("the_header_in_each_mode_and_its_menus_golden")
    else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let mut harness = Harness::new();
    let [first, second] = harness.squares;
    harness.select(&[harness.curve, first, second]);
    let bar = harness.bar().height();
    // The header in each mode: the chips show the active square's black fill and no stroke.
    for (mode, name) in [
        (Mode::Object, "viewport_header_object"),
        (Mode::Edit, "viewport_header_edit"),
        (Mode::LineMark, "viewport_header_line_mark"),
    ] {
        harness.session().set_mode(mode).unwrap();
        harness.frame();
        assert_golden(&offscreen.render(&mut harness, bar), name);
    }
    // Line Mark mode's shapes.
    harness.click(harness.rects().shape.center());
    assert_golden(
        &offscreen.render(&mut harness, 300.0),
        "viewport_header_mark_shape",
    );
    harness.close();
    harness.session().set_mode(Mode::Object).unwrap();
    harness.frame();
    let rects = harness.rects();
    let snapping = Vec2::new(rects.snapping.max.x - 4.0, rects.snapping.center().y);
    for (control, name, height) in [
        (rects.mode.center(), "viewport_header_mode_menu", 140.0),
        (rects.fill.center(), "viewport_header_fill", 400.0),
        (
            rects.orientation.center(),
            "viewport_header_orientation",
            200.0,
        ),
        (rects.pivot.center(), "viewport_header_pivot", 200.0),
        (snapping, "viewport_header_snapping", 440.0),
        (rects.overlays.center(), "viewport_header_overlays", 440.0),
    ] {
        // The pointer stays on the control: no item is highlighted.
        harness.click(control);
        assert_golden(&offscreen.render(&mut harness, height), name);
        harness.close();
    }
    gpu.assert_no_validation_errors();
}

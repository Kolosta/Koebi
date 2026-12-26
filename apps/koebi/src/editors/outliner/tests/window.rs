//! A window of several editors around the Outliner, and the Outliner's image.

use koebi_core::{Color, Extent};
use koebi_ui::{BarLayout, EditorHost};

use super::*;
use crate::canvas::CanvasViews;
use crate::editors::{Content, EditorKind, Editors, Host};

/// A viewport and two Outliners of one window, as the workspace draws them: each area its top
/// bar, then its content.
pub(super) struct Window {
    /// Whether the viewport's area draws after the Outliners' and not before.
    pub(super) viewport_last: bool,
    pub(super) editors: Editors,
    pub(super) content: Content,
    views: CanvasViews,
    pub(super) design: DesignSystem,
    styles: Styles,
    pub(super) state: UiState,
    pub(super) input: Input,
    pub(super) scene: Scene,
}

/// How tall each editor's top bar is, above its content.
const BAR: f32 = 28.0;

/// Where the content of each editor of [`Window`] lies, under its top bar ([`bar_of`]).
pub(super) const VIEWPORT: Rect = Rect::from_min_max(Vec2::new(0.0, BAR), Vec2::new(400.0, 480.0));
const LEFT: Rect = Rect::from_min_max(Vec2::new(400.0, BAR), Vec2::new(720.0, 480.0));
const RIGHT: Rect = Rect::from_min_max(Vec2::new(720.0, BAR), Vec2::new(1040.0, 480.0));

/// The top bar above the content `rect` of an editor of [`Window`].
pub(super) const fn bar_of(rect: Rect) -> Rect {
    Rect::from_min_max(Vec2::new(rect.min.x, 0.0), Vec2::new(rect.max.x, BAR))
}

impl Window {
    /// The editors in order: the viewport, the left Outliner, the right one.
    pub(super) fn ids() -> [EditorId; 3] {
        [1, 2, 3].map(EditorId::from_saved)
    }

    pub(super) fn new(document: Document) -> Self {
        let mut editors = Editors::default();
        let [viewport, left, right] = Self::ids();
        editors.set(viewport, EditorKind::Viewport);
        editors.set(left, EditorKind::Outliner);
        editors.set(right, EditorKind::Outliner);
        let mut content = Content::new();
        content.document.session_mut().replace(document);
        let design = DesignSystem::new(&koebi_tokens::KOEBI).expect("Koebi's schema is valid");
        let mut state = UiState::new();
        state.set_fonts(Fonts::with_embedded());
        let mut window = Self {
            viewport_last: false,
            editors,
            content,
            views: CanvasViews::default(),
            styles: Styles::resolve(&design),
            design,
            state,
            input: Input::new(),
            scene: Scene::new(),
        };
        window.frame();
        window
    }

    pub(super) fn frame(&mut self) {
        self.scene.clear();
        self.views.begin_frame();
        let whole = Rect::from_min_max(Vec2::ZERO, RIGHT.max);
        self.state.set_window(whole);
        let mut ui = Ui::new(&mut self.scene, &self.styles, &self.input, &mut self.state);
        let generation = self.content.document.generation();
        let windows = crate::editors::picking::TEST_WINDOWS;
        self.content.picking.enter(windows[0], generation);
        let mut host = Host {
            editors: &mut self.editors,
            content: &mut self.content,
            views: &mut self.views,
            design: &mut self.design,
            window: whole,
            titles: EditorKind::titles(),
            operation: None,
        };
        let areas = Self::ids().into_iter().zip([VIEWPORT, LEFT, RIGHT]);
        let mut draw = |(editor, rect): (EditorId, Rect)| {
            let bar = bar_of(rect);
            let (color, gap) = (
                ui.styles().workspace.top_bar,
                ui.styles().workspace.top_bar_gap,
            );
            ui.scene().push_rect(&RectPrimitive::new(bar, color));
            host.top_bar(&mut ui, editor, BarLayout::new(bar, gap));
            ui.clipped(rect, |ui| host.content(ui, editor, rect));
        };
        if self.viewport_last {
            areas.cycle().skip(1).take(3).for_each(&mut draw);
        } else {
            areas.for_each(&mut draw);
        }
        // As the window ends its frame.
        crate::editors::picking::elsewhere(&mut ui, whole, &mut host.content.picking);
        drop(ui);
        self.input.end_frame();
    }

    pub(super) fn view(&mut self, editor: EditorId) -> &View {
        &self.editors.entry(editor).outliner
    }

    fn click(&mut self, editor: EditorId, rect: Rect, target: Target) {
        let view = &self.editors.entry(editor).outliner;
        let height = rows_height(view, &self.design, &self.styles);
        let at = row_at(view, height, rect, target, 0);
        self.click_at(at);
    }

    /// A click at `at` with the button `secondary` or not, the frames after it drawn.
    pub(super) fn press_at(&mut self, at: Vec2, secondary: bool) {
        self.input
            .set_time(self.input.time() + Duration::from_secs(1));
        self.input.pointer_moved(at);
        self.frame();
        let button = if secondary {
            koebi_ui::PointerButton::Secondary
        } else {
            koebi_ui::PointerButton::Primary
        };
        self.input.button(button, true, at);
        self.input.button(button, false, at);
        self.frame();
        self.frame();
    }

    /// A click at `at`, the frames after it drawn.
    pub(super) fn click_at(&mut self, at: Vec2) {
        self.press_at(at, false);
    }

    /// Where the sync's button of the Outliner `editor` lies.
    pub(super) fn sync_button(&self, editor: EditorId) -> Vec2 {
        let id = WidgetId::new("editor").with(u64::from(editor.get()));
        let button = super::super::bar::id(id).with(super::super::bar::SYNC_BUTTON);
        self.state
            .widget_rect(button)
            .expect("the sync's button shows")
            .center()
    }

    pub(super) fn session(&mut self) -> &mut Session {
        self.content.document.session_mut()
    }

    fn selected(&mut self, editor: EditorId, target: Target) -> bool {
        let view = self.view(editor);
        view.list.is_selected(key(&view.rows, target))
    }
}

#[test]
fn outliners_and_viewports_share_the_selection_and_wait_for_each_other_s_gestures() {
    let sample = sample();
    let (tree, sun) = (sample.tree, sample.sun);
    let mut window = Window::new(sample.document);
    let [viewport, left, right] = Window::ids();
    window.click(left, LEFT, Target::Object(tree));
    assert_eq!(window.session().document().selection().objects(), [tree]);
    // The other Outliner shows it.
    assert!(window.selected(right, Target::Object(tree)));
    // While the viewport moves objects, a click in an Outliner selects nothing, and the rows
    // show the selection again.
    window
        .session()
        .begin(crate::tools::owner(viewport), "Move")
        .unwrap();
    window.click(left, LEFT, Target::Object(sun));
    assert_eq!(window.session().document().selection().objects(), [tree]);
    assert!(!window.selected(left, Target::Object(sun)));
    assert!(window.selected(left, Target::Object(tree)));
    // Once the move is over, it does.
    window.session().commit(crate::tools::owner(viewport));
    window.click(left, LEFT, Target::Object(sun));
    assert_eq!(window.session().document().selection().objects(), [sun]);
    assert!(window.selected(right, Target::Object(sun)));
}

/// Renders frames offscreen, the previews their rows ask for drawn by a canvas as the window's
/// GPU draws them.
pub(super) struct Offscreen<'a> {
    gpu: &'a koebi_testkit::HeadlessGpu,
    renderer: koebi_render::Renderer2D,
    canvas: koebi_canvas::Canvas,
    atlas: crate::canvas::PreviewAtlas,
    evaluator: koebi_doc::eval::Evaluator,
}

impl<'a> Offscreen<'a> {
    const FORMAT: koebi_gpu::TextureFormat = koebi_gpu::TextureFormat::Rgba8Unorm;

    pub(super) fn new(gpu: &'a koebi_testkit::HeadlessGpu) -> Self {
        let mut renderer =
            koebi_render::Renderer2D::new(&gpu.device, Self::FORMAT).expect("a renderer");
        renderer.set_fonts(Fonts::with_embedded());
        renderer
            .set_icons(koebi_icons::packed())
            .expect("a valid icon set");
        Self {
            gpu,
            renderer,
            canvas: koebi_canvas::Canvas::new(&gpu.device).expect("a canvas"),
            atlas: crate::canvas::PreviewAtlas::new(),
            evaluator: koebi_doc::eval::Evaluator::new(),
        }
    }

    /// A frame of `harness`, with the previews it shows: those its rows ask for are drawn,
    /// then shown by a frame more.
    pub(super) fn render(&mut self, harness: &mut Harness) -> koebi_testkit::Image {
        harness.frame();
        if harness.previews.any_wanted() {
            self.draw_previews(harness);
            harness.frame();
            self.draw_previews(harness);
        }
        let background: Color = harness
            .design
            .get(koebi_tokens::component::EDITOR_BACKGROUND_COLOR_DEFAULT);
        harness.scene.set_clear_color(background);
        let window = harness.window();
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the window's size in pixels"
        )]
        let extent = Extent::new(window.width() as u32, window.height() as u32);
        let Self { gpu, renderer, .. } = self;
        let scene = &harness.scene;
        gpu.render_offscreen(extent, Self::FORMAT, |encoder, target| {
            renderer
                .render(encoder, target, scene, 0, 1.0)
                .expect("the frame rendered");
        })
        .expect("offscreen rendering")
    }

    /// Draws the previews `harness`'s last frame asked for that changed, as the window does
    /// after its frame.
    fn draw_previews(&mut self, harness: &mut Harness) {
        let document = harness.session.document();
        let evaluator = &mut self.evaluator;
        harness
            .previews
            .programs(crate::canvas::previews::rows(|object| {
                evaluator.preview(document, object)
            }));
        let Self {
            gpu,
            renderer,
            canvas,
            atlas,
            ..
        } = self;
        gpu.device
            .submit_and_wait(|encoder| {
                atlas.render(
                    &gpu.device,
                    encoder,
                    canvas,
                    renderer,
                    &mut harness.previews,
                )
            })
            .expect("submitted");
    }
}

#[test]
fn the_outliner_in_collections_mode_golden() {
    let Some(gpu) = koebi_testkit::gpu_or_skip("the_outliner_in_collections_mode_golden") else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let mut sample = sample();
    ops::set_collection_visible(&mut sample.document, sample.far, false).unwrap();
    // Twelve rows of 20 in the image's 240.
    ops::delete(&mut sample.document, sample.sun).unwrap();
    let (sky, tree, clouds, far) = (sample.sky, sample.tree, sample.clouds, sample.far);
    let mut harness = Harness::sized(sample.document, 240.0);
    // Sky's two rows selected, Tree active with its dot; Far (hidden) and the Clouds folded,
    // counting theirs.
    harness.select_elsewhere(&[sky, tree]);
    harness.frame();
    for target in [Target::Object(clouds), Target::Collection(far)] {
        let folded = harness.key(target);
        harness.view.list.set_folded(folded, true);
    }
    for _ in 0..2 {
        harness.frame();
        harness
            .input
            .set_time(harness.input.time() + Duration::from_secs(10));
    }
    let image = offscreen.render(&mut harness);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    koebi_testkit::assert_golden_at(
        &root.join("tests").join("golden"),
        &std::env::temp_dir().join("koebi-golden-failures"),
        "outliner_collections",
        &image,
        koebi_testkit::Tolerance::new(3, 8),
    );
    gpu.assert_no_validation_errors();
}

#[test]
fn the_outliner_s_search_golden() {
    let Some(gpu) = koebi_testkit::gpu_or_skip("the_outliner_s_search_golden") else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let sample = sample();
    let (moon, clouds) = (sample.moon, sample.clouds);
    let bar = Styles::resolve(&DesignSystem::new(&koebi_tokens::KOEBI).expect("a schema"))
        .workspace
        .top_bar_height;
    let mut harness = Harness::sized(sample.document, 240.0 - bar).with_bar();
    // Found rows in green, one selected, the active one with its dot; what they lie under plain.
    harness.view.search.push('o');
    harness.select_elsewhere(&[clouds, moon]);
    for _ in 0..2 {
        harness.frame();
        harness
            .input
            .set_time(harness.input.time() + Duration::from_secs(10));
    }
    let image = offscreen.render(&mut harness);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    koebi_testkit::assert_golden_at(
        &root.join("tests").join("golden"),
        &std::env::temp_dir().join("koebi-golden-failures"),
        "outliner_search",
        &image,
        koebi_testkit::Tolerance::new(3, 8),
    );
    gpu.assert_no_validation_errors();
}

/// Review of the eyedropper: the light of the row an object may stand in covered its label.
#[test]
fn the_outliner_picking_for_the_eyedropper_golden() {
    let name = "the_outliner_picking_for_the_eyedropper_golden";
    let Some(gpu) = koebi_testkit::gpu_or_skip(name) else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let sample = sample();
    let (sky, tree, clouds) = (sample.sky, sample.tree, sample.clouds);
    let mut harness = Harness::sized(sample.document, 240.0);
    // The selection shows as it was; the tree's row lights under the pointer, its label over
    // the light; the sky's, which may not stand, does not.
    harness.select_elsewhere(&[clouds]);
    let asker = picking_asker(sky);
    harness.picking.start(asker, &[tree]);
    harness.frame();
    let at = harness.row(Target::Object(tree), 0);
    harness.input.pointer_moved(at);
    for _ in 0..2 {
        harness.frame();
        harness
            .input
            .set_time(harness.input.time() + Duration::from_secs(10));
    }
    let image = offscreen.render(&mut harness);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    koebi_testkit::assert_golden_at(
        &root.join("tests").join("golden"),
        &std::env::temp_dir().join("koebi-golden-failures"),
        "outliner_picking",
        &image,
        koebi_testkit::Tolerance::new(3, 8),
    );
    gpu.assert_no_validation_errors();
}

/// A frame of an Outliner 240 high (twelve rows) of [`sample`] with `selected` selected, the
/// `nth` row of the object or collection named `from` dragged onto the row named `to` and held
/// there until the rows settle, checked against the golden image `name`.
fn assert_drag_golden(name: &str, selected: &[NodeId], (from, nth): (&str, usize), to: &str) {
    let Some(gpu) = koebi_testkit::gpu_or_skip(name) else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let mut harness = Harness::sized(sample().document, 240.0);
    harness.select_elsewhere(selected);
    harness.frame();
    let target = |named: &str| {
        let rows = &harness.view.rows;
        rows.rows()
            .iter()
            .find(|row| rows.name(row) == named)
            .expect("a row of that name")
            .target
    };
    let (from, to) = (target(from), target(to));
    let (from, to) = (harness.row(from, nth), harness.row(to, 0));
    harness.input.pointer_moved(from);
    harness.frame();
    harness.input.primary_button(true, from);
    harness.frame();
    harness.input.pointer_moved(to);
    for _ in 0..3 {
        harness.frame();
        harness
            .input
            .set_time(harness.input.time() + Duration::from_secs(10));
    }
    assert!(harness.view.current().is_dragging());
    let image = offscreen.render(&mut harness);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    koebi_testkit::assert_golden_at(
        &root.join("tests").join("golden"),
        &std::env::temp_dir().join("koebi-golden-failures"),
        name,
        &image,
        koebi_testkit::Tolerance::new(3, 8),
    );
    gpu.assert_no_validation_errors();
}

#[test]
fn a_row_sliding_in_the_outliner_golden() {
    // Ground dragged from Back onto Front: its place in Back closes, room opens before Sky in
    // Front, which is highlighted, and the row slides at Front's members' level.
    assert_drag_golden("outliner_drag_row", &[], ("Ground", 0), "Front");
}

#[test]
fn a_selection_dragged_in_the_outliner_golden() {
    // Sky (through its two rows), Tree and the Clouds: a pill of two shapes and a group by
    // the pointer, the rows faded in place, Back highlighted.
    let sample = sample();
    assert_drag_golden(
        "outliner_drag_pill",
        &[sample.sky, sample.tree, sample.clouds],
        ("Tree", 0),
        "Back",
    );
}

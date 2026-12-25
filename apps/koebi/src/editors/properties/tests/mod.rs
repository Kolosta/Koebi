//! Tests of the Properties editor (#380): a [`Harness`] showing it in a window of its own,
//! the Object tab's header, Transform and Compositing panels ([`object`]), its Curve panel
//! ([`curve`]) and its Instance panel ([`instance`]), the tabs and the Paint tab's rails
//! ([`paint`]), the chosen paints' panels ([`settings`]), their rows following swatches
//! ([`swatches`]) and the rows of inputs links drive ([`links`]), the Modifiers tab
//! ([`modifiers`]) and the Document tab ([`document`]), editing the document's active object,
//! or how it is set up, in undo steps, with their images.

use std::time::Duration;

use koebi_core::{Color, Extent, Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_doc::ops::{self, Shape};
use koebi_doc::session::Owner;
use koebi_doc::{BlendMode, Document, NodeId, Selection, Session, SocketRef, transforms};
use koebi_geom::{Transform, Vector};
use koebi_render::Scene;
use koebi_text::Fonts;
use koebi_ui::{
    BarLayout, Input, ListItem, MENU_CHOOSE, MENU_CLOSE, MENU_NEXT, Styles, TEXT_CANCEL,
    TEXT_CONFIRM, Ui, UiState, WidgetId,
};
use koebi_workspace::EditorId;

use super::curve::ids as curve_ids;
use super::instance::ids as instance_ids;
use super::object::APPLY;
use super::object::ids as compositing_ids;
use super::{Panel, Shown, View, ids, kind_of, show, top_bar};
use crate::canvas::{PreviewAtlas, Previews};
use crate::editors::picking::Picking;

const ID: WidgetId = WidgetId::new("properties");

/// The format the golden image renders to.
const FORMAT: koebi_gpu::TextureFormat = koebi_gpu::TextureFormat::Rgba8Unorm;

/// The id of the Transform panel's field `index`: location x and y, rotation, scale x and y.
fn field(index: u64) -> WidgetId {
    ID.with(ids::TRANSFORM).with(index)
}

/// The id of the Compositing panel's part `part`.
fn compositing(part: u64) -> WidgetId {
    ID.with(ids::COMPOSITING).with(part)
}

/// A Properties editor in a window of its own, frame by frame, the operation a button asks for
/// run after each, as the window does.
struct Harness {
    session: Session,
    view: View,
    design: DesignSystem,
    styles: Styles,
    state: UiState,
    input: Input,
    rect: Rect,
    scene: Scene,
    items: Vec<ListItem<'static>>,
    /// The previews its rails ask for, as the window's.
    previews: Previews,
    /// The top bar its tabs show in, above the editor: none in the Object tab's tests.
    bar: Option<Rect>,
    /// The eyedropper's session, as the window's content keeps it.
    picking: Picking,
}

/// The height of the top bar of [`Harness::with_bar`], and the gap between its parts.
const BAR: (f32, f32) = (28.0, 4.0);

impl Harness {
    /// An editor of `document` 320 by 480, which shows the Object tab whole.
    fn new(document: Document) -> Self {
        Self::sized(document, 480.0)
    }

    /// An editor of `document` 320 wide and `height` high.
    fn sized(document: Document, height: f32) -> Self {
        let design = DesignSystem::new(&koebi_tokens::KOEBI).expect("Koebi's schema is valid");
        let mut state = UiState::new();
        state.set_fonts(Fonts::with_embedded());
        let mut input = Input::new();
        input.set_time(Duration::from_secs(1));
        let mut harness = Self {
            session: Session::new(document),
            view: View::default(),
            styles: Styles::resolve(&design),
            design,
            state,
            input,
            rect: Rect::from_origin_size(Vec2::ZERO, Vec2::new(320.0, height)),
            scene: Scene::new(),
            items: Vec::new(),
            previews: Previews::default(),
            bar: None,
            picking: Picking::default(),
        };
        // The first frame measures the panels' content, which the second shows whole.
        harness.frame();
        harness.frame();
        harness
    }

    /// An editor of `document` 320 by `height` under a top bar showing its tabs.
    fn with_bar(document: Document, height: f32) -> Self {
        let mut harness = Self::sized(document, height);
        harness.bar = Some(Rect::from_origin_size(Vec2::ZERO, Vec2::new(320.0, BAR.0)));
        harness.frame();
        harness.frame();
        harness
    }

    fn frame(&mut self) {
        self.scene.clear();
        self.previews.begin_frame();
        self.state.set_window(self.rect);
        // As the window begins its frame: the eyedropper's rows lie in it.
        self.picking
            .enter(crate::editors::picking::TEST_WINDOWS[0], 0);
        let asked;
        {
            let mut ui = Ui::new(&mut self.scene, &self.styles, &self.input, &mut self.state);
            let content = match self.bar {
                Some(bar) => {
                    let mut layout = BarLayout::new(bar, BAR.1);
                    top_bar(&mut ui, ID, &mut self.view, &mut layout, &self.session);
                    Rect::from_min_max(Vec2::new(self.rect.min.x, bar.max.y), self.rect.max)
                }
                None => self.rect,
            };
            let shown = Shown {
                editor: EditorId::from_saved(5),
                session: &mut self.session,
                window: self.rect,
                items: &mut self.items,
                previews: &mut self.previews,
                picking: &mut self.picking,
            };
            asked = show(&mut ui, ID, content, &self.design, &mut self.view, shown);
            // As the window ends its frame: a press here ends the eyedropper's session.
            crate::editors::picking::elsewhere(&mut ui, self.rect, &mut self.picking);
        }
        if let Some(operation) = asked {
            crate::operations::run(operation, &mut self.session);
        }
        self.input.end_frame();
    }

    #[track_caller]
    fn rect_of(&self, id: WidgetId) -> Rect {
        self.state
            .widget_rect(id)
            .unwrap_or_else(|| panic!("{id:?} was not laid out"))
    }

    /// A click on the control `id`, a second after the last.
    fn click(&mut self, id: WidgetId) {
        let at = self.rect_of(id).center();
        self.input
            .set_time(self.input.time() + Duration::from_secs(1));
        self.input.pointer_moved(at);
        self.frame();
        self.input.primary_button(true, at);
        self.frame();
        self.input.primary_button(false, at);
        self.frame();
    }

    /// Clicks the field `id`, types `text` and confirms it; the field shows its value again
    /// the frame after.
    fn type_in(&mut self, id: WidgetId, text: &str) {
        self.click(id);
        self.input.typed(text);
        self.frame();
        self.input.trigger(&TEXT_CONFIRM);
        self.frame();
        self.frame();
    }

    /// Opens the dropdown `dropdown` of an object's row, types `search` and chooses with Enter
    /// what it finds first.
    fn pick(&mut self, dropdown: WidgetId, search: &str) {
        self.click(dropdown);
        self.input.typed(search);
        self.frame();
        self.frame();
        self.input.trigger(&TEXT_CONFIRM);
        self.frame();
        self.frame();
    }

    /// Clicks the eyedropper `eyedropper` and picks `object` with it, as a viewport or an
    /// Outliner does: whether it may stand there. One that may not leaves the session going.
    fn eyedrop(&mut self, eyedropper: WidgetId, object: NodeId) -> bool {
        self.click(eyedropper);
        assert!(self.picking.is_picking(), "the eyedropper picks");
        let picked = self.picking.pick(object);
        self.frame();
        self.frame();
        picked
    }

    /// Opens dropdown `id` and chooses its item `index` with the keys.
    fn choose(&mut self, id: WidgetId, index: usize) {
        self.click(id);
        for _ in 0..=index {
            self.input.trigger(&MENU_NEXT);
            self.frame();
        }
        self.input.trigger(&MENU_CHOOSE);
        self.frame();
        self.frame();
    }

    fn document(&self) -> &Document {
        self.session.document()
    }

    /// Makes `object` the only one selected, and active, as another window does.
    fn activate(&mut self, object: NodeId) {
        let mut selection = Selection::default();
        selection.select(object);
        self.session
            .select(Owner(99), selection)
            .expect("no gesture runs");
        self.frame();
    }

    fn name(&self, object: NodeId) -> String {
        self.document()
            .graph()
            .node(object)
            .expect("a node")
            .name
            .clone()
    }

    fn steps(&self) -> usize {
        self.document().undo_labels().count()
    }

    fn last_step(&self) -> Option<&str> {
        self.document().undo_labels().last()
    }

    fn local(&self, object: NodeId) -> Transform {
        transforms::local(self.document().graph(), object).expect("an object")
    }
}

/// A document of a square 20 wide at (40, 30) and a group of a smaller one, `active` of them
/// active: the square (0) or the group (1).
fn document(active: usize) -> (Document, [NodeId; 2]) {
    let (mut document, page) = ops::new_document().unwrap();
    let square = ops::add_shape(
        &mut document,
        page.stack,
        Shape::Rectangle(Vector::new(20.0, 20.0)),
    )
    .unwrap();
    ops::rename(&mut document, square, "Square").unwrap();
    ops::set_location(&mut document, square, Vector::new(40.0, 30.0)).unwrap();
    let member = ops::add_shape(
        &mut document,
        page.stack,
        Shape::Rectangle(Vector::new(8.0, 8.0)),
    )
    .unwrap();
    let group = ops::group(&mut document, &[member]).unwrap();
    let objects = [square, group];
    let mut selection = Selection::default();
    selection.select(objects[active]);
    document.select(selection, "Select");
    (document, objects)
}

/// Renders `harness`'s frame 320 by 240 and compares it with the golden image `name`: the
/// last one, or when its rails ask for vignettes, the frame after they are drawn as the
/// window's GPU draws them.
fn assert_golden(harness: &mut Harness, name: &str) {
    let Some(gpu) = koebi_testkit::gpu_or_skip(name) else {
        return;
    };
    let mut renderer = koebi_render::Renderer2D::new(&gpu.device, FORMAT).expect("a renderer");
    renderer.set_fonts(Fonts::with_embedded());
    renderer
        .set_icons(koebi_icons::packed())
        .expect("a valid icon set");
    if harness.previews.any_wanted() {
        let mut canvas = koebi_canvas::Canvas::new(&gpu.device).expect("a canvas");
        let mut atlas = PreviewAtlas::new();
        let mut evaluator = koebi_doc::eval::Evaluator::new();
        // Drawn after the frame that asked for them, shown by the next.
        for _ in 0..2 {
            let mut previewer = evaluator.previewer(harness.session.document());
            harness
                .previews
                .programs(|node| previewer.preview(node).or_else(|| previewer.vignette(node)));
            let previews = &mut harness.previews;
            gpu.device
                .submit_and_wait(|encoder| {
                    atlas.render(&gpu.device, encoder, &mut canvas, &mut renderer, previews)
                })
                .expect("submitted");
            harness.frame();
        }
    }
    let mut scene = harness.scene.clone();
    let background: Color = harness
        .design
        .get(koebi_tokens::component::EDITOR_BACKGROUND_COLOR_DEFAULT);
    scene.set_clear_color(background);
    let image = gpu
        .render_offscreen(Extent::new(320, 240), FORMAT, |encoder, target| {
            renderer
                .render(encoder, target, &scene, 0, 1.0)
                .expect("the frame rendered");
        })
        .expect("offscreen rendering");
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

mod along;
mod arrays;
mod curve;
mod document;
mod instance;
mod links;
mod modifiers;
mod object;
mod paint;
mod settings;
mod swatches;

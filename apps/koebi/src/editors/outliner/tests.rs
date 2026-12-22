//! Tests of the Outliner (#360): rows from the document, the selection shared with the session
//! and the other editors, toggles, renaming, keys, steady frames, its image.

use std::time::Duration;

use koebi_core::input::Modifiers;
use koebi_core::{Color, Extent, Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_doc::ops::{self, Shape};
use koebi_doc::session::Owner;
use koebi_doc::{CollectionId, ColorTag, Document, NodeId, Session};
use koebi_geom::Vector;
use koebi_render::Scene;
use koebi_text::Fonts;
use koebi_ui::{
    EditorHost, Input, ListItem, PointerButton, Styles, TEXT_CANCEL, TEXT_CONFIRM, Ui, UiState,
    WidgetId,
};
use koebi_workspace::EditorId;

use super::rows::{Rows, Target};
use super::{FOLD_ALL, SHOW_ACTIVE, Shown, UNFOLD_ALL, View, show};
use crate::canvas::CanvasViews;
use crate::editors::{Content, EditorKind, Editors, Host};

/// The objects and collections of [`sample`], by name.
struct Sample {
    document: Document,
    back: CollectionId,
    far: CollectionId,
    front: CollectionId,
    sky: NodeId,
    tree: NodeId,
    leaf: NodeId,
    clouds: NodeId,
    sun: NodeId,
    moon: NodeId,
}

/// A document of every kind of row:
/// - Back (blue) holds Sky and Ground, and Far inside it holds Hill;
/// - Front holds Sky too, and Tree with Leaf, its child;
/// - Clouds, a group of Cloud A and Cloud B, Sun and Moon (hidden) lie in no collection.
fn sample() -> Sample {
    let (mut document, page) = ops::new_document().unwrap();
    let doc = &mut document;
    let add = |doc: &mut Document, name: &str| {
        let object =
            ops::add_shape(doc, page.stack, Shape::Rectangle(Vector::new(10.0, 10.0))).unwrap();
        ops::rename(doc, object, name).unwrap();
        object
    };
    let [sky, ground, hill, tree, leaf, cloud_a, cloud_b, sun, moon] = [
        "Sky", "Ground", "Hill", "Tree", "Leaf", "Cloud A", "Cloud B", "Sun", "Moon",
    ]
    .map(|name| add(doc, name));
    let clouds = ops::group(doc, &[cloud_b, cloud_a]).unwrap();
    ops::rename(doc, clouds, "Clouds").unwrap();
    ops::parent(doc, leaf, tree).unwrap();
    ops::set_visible(doc, moon, false).unwrap();
    let back = ops::add_collection(doc, "Back", None).unwrap();
    let far = ops::add_collection(doc, "Far", Some(back)).unwrap();
    let front = ops::add_collection(doc, "Front", None).unwrap();
    ops::set_collection_color(doc, back, ColorTag::Blue).unwrap();
    for (collection, object) in [
        (back, sky),
        (back, ground),
        (far, hill),
        (front, sky),
        (front, tree),
        (front, leaf),
    ] {
        ops::link_to_collection(doc, collection, object).unwrap();
    }
    ops::rename(doc, page.page, "Page 1").unwrap();
    Sample {
        document,
        back,
        far,
        front,
        sky,
        tree,
        leaf,
        clouds,
        sun,
        moon,
    }
}

/// The rows' names, indented two spaces a level.
fn outline(rows: &Rows) -> Vec<String> {
    rows.rows()
        .iter()
        .map(|row| {
            let name = match row.target {
                Target::Project => "(project)",
                _ => rows.name(row),
            };
            format!("{}{name}", "  ".repeat(usize::from(row.depth)))
        })
        .collect()
}

/// The names of the rows of `rows` for which `keep` holds.
fn names(rows: &Rows, keep: impl Fn(&super::rows::Row) -> bool) -> Vec<&str> {
    rows.rows()
        .iter()
        .filter(|row| keep(row))
        .map(|row| rows.name(row))
        .collect()
}

/// The key of the first row showing `target`.
fn key(rows: &Rows, target: Target) -> u64 {
    rows.rows()
        .iter()
        .find(|row| row.target == target)
        .expect("such a row")
        .key
}

#[test]
fn rows_list_collections_then_the_objects_in_none_then_the_pages() {
    let sample = sample();
    let mut rows = Rows::default();
    rows.build(&sample.document);
    assert_eq!(
        outline(&rows),
        [
            "(project)",
            "  Back",
            "    Far",
            "      Hill",
            "    Ground",
            "    Sky",
            "  Front",
            "    Sky",
            "    Tree",
            "      Leaf",
            "  Clouds",
            "    Cloud A",
            "    Cloud B",
            "  Moon",
            "  Sun",
            "  Page 1",
        ]
    );
}

#[test]
fn hidden_rows_dim_what_lies_inside_them_and_keys_stay_through_edits() {
    let mut sample = sample();
    ops::set_collection_visible(&mut sample.document, sample.back, false).unwrap();
    let mut rows = Rows::default();
    rows.build(&sample.document);
    // Sky, hidden by Back, dims in Front too: a collection hides what it holds everywhere.
    assert_eq!(
        names(&rows, |row| row.dimmed),
        ["Back", "Far", "Hill", "Ground", "Sky", "Sky", "Moon"]
    );
    assert_eq!(names(&rows, |row| row.hidden), ["Back", "Moon"]);
    // Sky's two rows have keys of their own, and every key is one row's.
    let skies: Vec<u64> = rows
        .rows()
        .iter()
        .filter(|row| row.target == Target::Object(sample.sky))
        .map(|row| row.key)
        .collect();
    assert_eq!(skies.len(), 2);
    assert_ne!(skies[0], skies[1]);
    let sorted = |rows: &Rows| {
        let mut keys: Vec<u64> = rows.rows().iter().map(|row| row.key).collect();
        keys.sort_unstable();
        keys
    };
    let before = sorted(&rows);
    let mut unique = before.clone();
    unique.dedup();
    assert_eq!(unique, before);
    // A rename moves a row, and keeps every key.
    ops::rename(&mut sample.document, sample.sun, "Aurora").unwrap();
    rows.build(&sample.document);
    assert_eq!(sorted(&rows), before);
    assert_eq!(rows.name(&rows.rows()[10]), "Aurora");
}

/// The middle of the label of the `nth` row showing `target` in an Outliner drawn in `rect`,
/// nothing being folded.
fn row_at(view: &View, styles: &Styles, rect: Rect, target: Target, nth: usize) -> Vec2 {
    let index = view
        .rows
        .rows()
        .iter()
        .enumerate()
        .filter(|(_, row)| row.target == target)
        .nth(nth)
        .map(|(index, _)| index)
        .expect("such a row");
    #[allow(clippy::cast_precision_loss, reason = "a few rows")]
    let y = styles.list.row_height * (index as f32 + 0.5);
    rect.min + Vec2::new(rect.width() * 0.4, y)
}

/// An Outliner in a window of its own, frame by frame, the window's operations run after each.
struct Harness {
    session: Session,
    view: View,
    design: DesignSystem,
    styles: Styles,
    state: UiState,
    input: Input,
    items: Vec<ListItem<'static>>,
    rect: Rect,
    scene: Scene,
}

fn editor() -> EditorId {
    EditorId::from_saved(4)
}

impl Harness {
    fn new(document: Document) -> Self {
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
            items: Vec::new(),
            rect: Rect::from_origin_size(Vec2::ZERO, Vec2::new(320.0, 480.0)),
            scene: Scene::new(),
        };
        harness.frame();
        harness
    }

    fn frame(&mut self) {
        self.scene.clear();
        self.state.set_window(self.rect);
        {
            let mut ui = Ui::new(&mut self.scene, &self.styles, &self.input, &mut self.state);
            let shown = Shown {
                editor: editor(),
                generation: 0,
                session: &mut self.session,
                design: &self.design,
            };
            show(
                &mut ui,
                WidgetId::new("outliner"),
                self.rect,
                &mut self.view,
                shown,
                &mut self.items,
            );
        }
        // As the window does after its frame: the operations triggered run.
        for operation in crate::operations::all() {
            if self.input.triggered(operation.action()) && operation.poll(&self.session) {
                operation.run(&mut self.session);
            }
        }
        self.input.end_frame();
    }

    fn row(&self, target: Target, nth: usize) -> Vec2 {
        row_at(&self.view, &self.styles, self.rect, target, nth)
    }

    /// A click at `at` holding `modifiers`, a second after the last.
    fn click(&mut self, at: Vec2, modifiers: Modifiers) {
        self.input
            .set_time(self.input.time() + Duration::from_secs(1));
        self.press(at, modifiers);
    }

    /// Two clicks at `at`, at once.
    fn double_click(&mut self, at: Vec2) {
        self.click(at, Modifiers::NONE);
        self.press(at, Modifiers::NONE);
        self.frame();
    }

    fn press(&mut self, at: Vec2, modifiers: Modifiers) {
        self.input.set_modifiers(modifiers);
        self.input.pointer_moved(at);
        self.frame();
        self.input.primary_button(true, at);
        self.input.primary_button(false, at);
        self.frame();
        self.input.set_modifiers(Modifiers::NONE);
    }

    /// Triggers `action` with the pointer over the Outliner.
    fn trigger(&mut self, action: &'static koebi_input::ActionDef) {
        self.input.pointer_moved(self.rect.center());
        self.input.trigger(action);
        self.frame();
    }

    fn document(&self) -> &Document {
        self.session.document()
    }

    fn selected(&self) -> Vec<NodeId> {
        let mut objects = self.document().selection().objects().to_vec();
        objects.sort_unstable();
        objects
    }

    fn active(&self) -> Option<NodeId> {
        self.document().selection().active()
    }

    fn steps(&self) -> usize {
        self.document().undo_labels().count()
    }

    /// Whether each row showing `target` shows selected.
    fn rows_selected(&self, target: Target) -> Vec<bool> {
        self.view
            .rows
            .rows()
            .iter()
            .filter(|row| row.target == target)
            .map(|row| self.view.list.is_selected(row.key))
            .collect()
    }

    fn key(&self, target: Target) -> u64 {
        key(&self.view.rows, target)
    }

    /// Selects `objects` as another editor does, the last active.
    fn select_elsewhere(&mut self, objects: &[NodeId]) {
        let mut selection = self.document().selection().clone();
        selection.clear();
        for &object in objects {
            selection.select(object);
        }
        self.session.select(Owner(1), selection).unwrap();
    }
}

#[cfg(target_vendor = "apple")]
const PRIMARY: Modifiers = Modifiers::LEFT_GUI;
#[cfg(not(target_vendor = "apple"))]
const PRIMARY: Modifiers = Modifiers::LEFT_CTRL;

#[test]
fn clicks_select_objects_and_collections_in_the_session() {
    let sample = sample();
    let (sky, tree, sun, front) = (sample.sky, sample.tree, sample.sun, sample.front);
    let mut harness = Harness::new(sample.document);
    harness.click(harness.row(Target::Object(tree), 0), Modifiers::NONE);
    assert_eq!(harness.selected(), [tree]);
    assert_eq!(harness.active(), Some(tree));
    // An object in two collections: one click selects both its rows.
    harness.click(harness.row(Target::Object(sky), 1), PRIMARY);
    harness.frame();
    assert_eq!(harness.rows_selected(Target::Object(sky)), [true, true]);
    assert_eq!(harness.active(), Some(sky));
    // Alt adds Sun and leaves Sky active.
    harness.click(harness.row(Target::Object(sun), 0), Modifiers::LEFT_ALT);
    let mut expected = vec![sky, tree, sun];
    expected.sort_unstable();
    assert_eq!(harness.selected(), expected);
    assert_eq!(harness.active(), Some(sky));
    // A collection is selected as objects are, and a plain click selects it alone.
    harness.click(harness.row(Target::Collection(front), 0), Modifiers::NONE);
    let selection = harness.document().selection();
    assert_eq!(selection.collections(), [front]);
    assert_eq!(selection.objects(), []);
    // A click below the rows deselects everything.
    let below = Vec2::new(120.0, harness.rect.max.y - 4.0);
    harness.click(below, Modifiers::NONE);
    assert!(harness.document().selection().is_empty());
}

#[test]
fn a_right_click_leaves_the_selection_and_another_editor_s_shows_at_once() {
    let sample = sample();
    let (tree, leaf) = (sample.tree, sample.leaf);
    let mut harness = Harness::new(sample.document);
    harness.click(harness.row(Target::Object(tree), 0), Modifiers::NONE);
    let at = harness.row(Target::Object(leaf), 0);
    harness.input.pointer_moved(at);
    harness.frame();
    for down in [true, false] {
        harness.input.button(PointerButton::Secondary, down, at);
        harness.frame();
    }
    assert_eq!(harness.selected(), [tree]);
    // A viewport selects Leaf: the Outliner shows it at once, Leaf's row active.
    harness.select_elsewhere(&[leaf]);
    harness.frame();
    assert_eq!(harness.rows_selected(Target::Object(leaf)), [true]);
    assert_eq!(harness.rows_selected(Target::Object(tree)), [false]);
    let leaf_row = harness.key(Target::Object(leaf));
    assert_eq!(harness.view.list.active(), Some(leaf_row));
}

#[test]
fn eyes_and_selectable_toggles_switch_in_one_step_each() {
    let sample = sample();
    let (moon, back, far) = (sample.moon, sample.back, sample.far);
    let mut harness = Harness::new(sample.document);
    let side = harness.styles.list.row_height;
    let list = harness.styles.list;
    let end = harness.rect.max.x - list.padding.max(harness.styles.scroll.margin);
    let slot = |harness: &Harness, target, slot: f32| {
        Vec2::new(end - side * (slot + 0.5), harness.row(target, 0).y)
    };
    let steps = harness.steps();
    harness.click(slot(&harness, Target::Object(moon), 0.0), Modifiers::NONE);
    assert!(ops::visibility(harness.document(), moon).unwrap().visible);
    assert_eq!(harness.steps(), steps + 1);
    // A click on a toggle selects nothing.
    assert_eq!(harness.selected(), []);
    harness.click(
        slot(&harness, Target::Collection(back), 0.0),
        Modifiers::NONE,
    );
    harness.click(
        slot(&harness, Target::Collection(back), 1.0),
        Modifiers::NONE,
    );
    let collection = harness.document().collections().get(back).unwrap();
    assert!(!collection.visible && !collection.selectable);
    assert_eq!(harness.steps(), steps + 3);
    // What Back holds dims at once.
    harness.frame();
    let rows = &harness.view.rows;
    assert!(rows.of(key(rows, Target::Collection(far))).unwrap().dimmed);
}

#[test]
fn a_double_click_renames_in_one_step_and_escape_keeps_the_name() {
    let sample = sample();
    let (sun, front) = (sample.sun, sample.front);
    let mut harness = Harness::new(sample.document);
    // The first click selects, a step of its own.
    harness.double_click(harness.row(Target::Object(sun), 0));
    assert!(harness.view.list.renaming().is_some());
    let steps = harness.steps();
    harness.input.typed("Star");
    harness.frame();
    harness.input.trigger(&TEXT_CONFIRM);
    harness.frame();
    let name = harness.document().graph().node(sun).unwrap().name.clone();
    assert_eq!(name, "Star");
    assert_eq!(harness.steps(), steps + 1);
    assert_eq!(harness.document().undo_labels().last(), Some("Rename"));
    // Escape: the collection keeps its name, and no step is made.
    harness.double_click(harness.row(Target::Collection(front), 0));
    let steps = harness.steps();
    harness.input.typed("Near");
    harness.frame();
    harness.input.trigger(&TEXT_CANCEL);
    harness.frame();
    let collection = harness.document().collections().get(front).unwrap();
    assert_eq!(collection.name, "Front");
    assert_eq!(harness.steps(), steps);
}

#[test]
fn delete_takes_the_selected_objects_and_collections_in_one_step() {
    let sample = sample();
    let (sun, front, tree, leaf) = (sample.sun, sample.front, sample.tree, sample.leaf);
    let mut harness = Harness::new(sample.document);
    harness.click(harness.row(Target::Object(sun), 0), Modifiers::NONE);
    harness.click(harness.row(Target::Collection(front), 0), PRIMARY);
    let steps = harness.steps();
    harness.trigger(&crate::operations::outliner::DELETE);
    let document = harness.document();
    assert!(document.graph().node(sun).is_none());
    assert!(document.collections().get(front).is_none());
    // What the collection held stays in the document.
    assert!(document.graph().node(tree).is_some() && document.graph().node(leaf).is_some());
    assert!(document.selection().is_empty());
    assert_eq!(harness.steps(), steps + 1);
    harness.frame();
    let rows = harness.view.rows.rows();
    assert!(rows.iter().all(|row| row.target != Target::Object(sun)));
}

#[test]
fn show_active_unfolds_what_holds_the_active_row_and_folds_go_all_at_once() {
    let sample = sample();
    let (leaf, tree, front, clouds) = (sample.leaf, sample.tree, sample.front, sample.clouds);
    let mut harness = Harness::new(sample.document);
    harness.trigger(&FOLD_ALL);
    let folded = |harness: &Harness, target| harness.view.list.is_folded(harness.key(target));
    assert!(folded(&harness, Target::Object(tree)));
    assert!(folded(&harness, Target::Object(clouds)));
    // The project stays open: what it holds shows, folded.
    assert!(!folded(&harness, Target::Project));
    // Leaf active, then Numpad .: what holds its row unfolds, and it is the list's active row.
    harness.select_elsewhere(&[leaf]);
    harness.trigger(&SHOW_ACTIVE);
    assert!(!folded(&harness, Target::Object(tree)));
    assert!(!folded(&harness, Target::Collection(front)));
    assert!(folded(&harness, Target::Object(clouds)));
    let leaf_row = harness.key(Target::Object(leaf));
    assert_eq!(harness.view.list.active(), Some(leaf_row));
    // One row unfolded: Fold all folds them all again; then Unfold all opens them all.
    harness.trigger(&FOLD_ALL);
    assert!(folded(&harness, Target::Object(tree)));
    harness.trigger(&UNFOLD_ALL);
    assert!(!folded(&harness, Target::Object(tree)));
    assert!(!folded(&harness, Target::Object(clouds)));
}

#[test]
fn steady_frames_of_the_outliner_allocate_nothing() {
    let sample = sample();
    let sky = sample.sky;
    let mut harness = Harness::new(sample.document);
    harness.click(harness.row(Target::Object(sky), 0), Modifiers::NONE);
    harness
        .input
        .pointer_moved(harness.row(Target::Object(sky), 1));
    // The first frames lay the rows out and size what they reuse.
    for _ in 0..3 {
        harness.frame();
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(count, 0, "a steady frame of the Outliner allocates nothing");
}

/// A viewport and two Outliners of one window, as the workspace draws them.
struct Window {
    editors: Editors,
    content: Content,
    views: CanvasViews,
    design: DesignSystem,
    styles: Styles,
    state: UiState,
    input: Input,
    scene: Scene,
}

/// Where each editor of [`Window`] lies.
const VIEWPORT: Rect = Rect::from_min_max(Vec2::new(0.0, 0.0), Vec2::new(400.0, 480.0));
const LEFT: Rect = Rect::from_min_max(Vec2::new(400.0, 0.0), Vec2::new(720.0, 480.0));
const RIGHT: Rect = Rect::from_min_max(Vec2::new(720.0, 0.0), Vec2::new(1040.0, 480.0));

impl Window {
    /// The editors in order: the viewport, the left Outliner, the right one.
    fn ids() -> [EditorId; 3] {
        [1, 2, 3].map(EditorId::from_saved)
    }

    fn new(document: Document) -> Self {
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

    fn frame(&mut self) {
        self.scene.clear();
        self.views.begin_frame();
        let whole = Rect::from_min_max(Vec2::ZERO, RIGHT.max);
        self.state.set_window(whole);
        let mut ui = Ui::new(&mut self.scene, &self.styles, &self.input, &mut self.state);
        let mut host = Host {
            editors: &mut self.editors,
            content: &mut self.content,
            views: &mut self.views,
            design: &mut self.design,
            window: whole,
            titles: EditorKind::titles(),
            operation: None,
        };
        for (editor, rect) in Self::ids().into_iter().zip([VIEWPORT, LEFT, RIGHT]) {
            host.content(&mut ui, editor, rect);
        }
        drop(ui);
        self.input.end_frame();
    }

    fn view(&mut self, editor: EditorId) -> &View {
        &self.editors.entry(editor).outliner
    }

    fn click(&mut self, editor: EditorId, rect: Rect, target: Target) {
        let at = row_at(
            &self.editors.entry(editor).outliner,
            &self.styles,
            rect,
            target,
            0,
        );
        self.input
            .set_time(self.input.time() + Duration::from_secs(1));
        self.input.pointer_moved(at);
        self.frame();
        self.input.primary_button(true, at);
        self.input.primary_button(false, at);
        self.frame();
        self.frame();
    }

    fn session(&mut self) -> &mut Session {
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

/// Renders frames offscreen.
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

    /// A frame of `harness`.
    fn render(&mut self, harness: &mut Harness) -> koebi_testkit::Image {
        harness.frame();
        let background: Color = harness
            .design
            .get(koebi_tokens::component::EDITOR_BACKGROUND_COLOR_DEFAULT);
        harness.scene.set_clear_color(background);
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the window's size in pixels"
        )]
        let extent = Extent::new(harness.rect.width() as u32, harness.rect.height() as u32);
        let Self { gpu, renderer } = self;
        let scene = &harness.scene;
        gpu.render_offscreen(extent, Self::FORMAT, |encoder, target| {
            renderer
                .render(encoder, target, scene, 0, 1.0)
                .expect("the frame rendered");
        })
        .expect("offscreen rendering")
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
    let (sky, tree, clouds) = (sample.sky, sample.tree, sample.clouds);
    let mut harness = Harness::new(sample.document);
    // Sky's two rows selected, Tree active with its dot; the Clouds folded, counting theirs.
    harness.select_elsewhere(&[sky, tree]);
    harness.frame();
    let folded = harness.key(Target::Object(clouds));
    harness.view.list.set_folded(folded, true);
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

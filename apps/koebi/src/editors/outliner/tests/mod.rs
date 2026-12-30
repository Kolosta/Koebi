//! Tests of the Outliner (#360): [`rows`] from the document, the [`selection`] shared with the
//! session, [`editing`] (toggles, renaming, Delete, keys, steady frames), what the [`filter`]
//! and the search list, the [`sync`] with a viewport, rows moved by [`drag`], the [`menu`]s,
//! the rows of what objects hold ([`parts`]) and what folded rows show of it ([`summaries`]),
//! the [`layers`] mode (#369), its rows dragged in [`stacks`], its [`masks`] and clips and its
//! customized [`clusters`], [`groups`] as objects (#517), and a [`window`] of several editors,
//! with the Outliner's images.

mod clusters;
mod drag;
mod editing;
mod filter;
mod groups;
mod layers;
mod masks;
mod menu;
mod parts;
mod picking;
mod rows;
mod selection;
mod stacks;
mod summaries;
mod sync;
mod window;

use std::time::Duration;

use koebi_core::input::Modifiers;
use koebi_core::{Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_doc::file::PreviewZone;
use koebi_doc::ops::{self, Shape};
use koebi_doc::session::Owner;
use koebi_doc::{CollectionId, ColorTag, Document, NodeId, Session};
use koebi_geom::Vector;
use koebi_render::{RectPrimitive, Scene};
use koebi_text::Fonts;
use koebi_ui::{BarLayout, Input, ListItem, Styles, Ui, UiState, WidgetId};
use koebi_workspace::EditorId;

use super::look::Style;
use super::mode::Mode;
use super::rows::{Layout, Row, Rows, Target};
use super::{Shown, View, show};
use crate::canvas::Previews;
use crate::editors::picking::Picking;
use crate::editors::viewport::Chosen;

/// An object of [`sample`]: its name, its center and size, its linear color.
type Look = (&'static str, [f64; 4], [f32; 3]);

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
///
/// Each is a rectangle of its own size, place and color on the page, a landscape: their
/// previews tell them apart.
fn sample() -> Sample {
    let (mut document, page) = ops::new_document().unwrap();
    let doc = &mut document;
    let add = |doc: &mut Document, (name, [x, y, width, height], [r, g, b]): Look| {
        let size = Vector::new(width, height);
        let object = ops::add_shape(doc, page.stack, Shape::Rectangle(size)).unwrap();
        ops::rename(doc, object, name).unwrap();
        let fill = ops::paints(doc, object).next().unwrap();
        let location = koebi_doc::Value::Vector(Vector::new(x, y));
        let color = koebi_doc::Value::Color(koebi_core::LinearRgba::new(r, g, b, 1.0));
        for (node, index, value) in [
            (
                object,
                koebi_doc::kinds::path_object::LOCATION.index(),
                location,
            ),
            (fill, koebi_doc::kinds::fill::COLOR.index(), color),
        ] {
            doc.apply(koebi_doc::Edit::SetInput { node, index, value })
                .unwrap();
        }
        object
    };
    let [sky, ground, hill, tree, leaf, cloud_a, cloud_b, sun, moon] = [
        ("Sky", [148.5, 50.0, 297.0, 100.0], [0.2, 0.45, 0.85]),
        ("Ground", [148.5, 180.0, 297.0, 60.0], [0.08, 0.3, 0.05]),
        ("Hill", [200.0, 140.0, 160.0, 40.0], [0.15, 0.35, 0.06]),
        ("Tree", [80.0, 135.0, 10.0, 50.0], [0.2, 0.08, 0.02]),
        ("Leaf", [80.0, 105.0, 40.0, 30.0], [0.03, 0.25, 0.04]),
        ("Cloud A", [60.0, 40.0, 50.0, 16.0], [0.9, 0.9, 0.9]),
        ("Cloud B", [100.0, 30.0, 40.0, 14.0], [0.7, 0.74, 0.8]),
        ("Sun", [240.0, 35.0, 30.0, 30.0], [1.0, 0.6, 0.02]),
        ("Moon", [272.0, 25.0, 16.0, 16.0], [0.7, 0.7, 0.55]),
    ]
    .map(|look| add(doc, look));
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

/// The rows' names, indented two spaces a level, those of what objects hold aside
/// ([`parts`]).
fn outline(rows: &Rows) -> Vec<String> {
    rows.rows()
        .iter()
        .filter(|row| row.target.part().is_none())
        .map(|row| {
            let name = match row.target {
                Target::Project => "(project)",
                _ => rows.name(row),
            };
            format!("{}{name}", "  ".repeat(usize::from(row.depth)))
        })
        .collect()
}

/// The names of the rows of `rows` for which `keep` holds, those of what objects hold aside.
fn names(rows: &Rows, keep: impl Fn(&Row) -> bool) -> Vec<&str> {
    rows.rows()
        .iter()
        .filter(|row| row.target.part().is_none() && keep(row))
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

/// The height of the rows `view` shows, at a scale of 1: Layers rows are taller.
fn rows_height(view: &View, design: &DesignSystem, styles: &Styles) -> f32 {
    super::row_height(view.layout(), &Style::resolve(design), 1.0).unwrap_or(styles.list.row_height)
}

/// The middle of the label of the `nth` row shown of those showing `target` in an Outliner
/// drawn in `rect`, unscrolled, its rows `height` high: rows inside folded ones do not show.
fn row_at(view: &View, height: f32, rect: Rect, target: Target, nth: usize) -> Vec2 {
    let list = view.current();
    let mut shown = Vec::new();
    let mut folded: Option<u16> = None;
    for listed in view.listing.listed() {
        if folded.is_some_and(|depth| listed.depth > depth) {
            continue;
        }
        folded = None;
        let Some(row) = view.rows.at(listed.row) else {
            continue;
        };
        shown.push(row.target);
        if list.is_folded(row.key) {
            folded = Some(listed.depth);
        }
    }
    let index = shown
        .iter()
        .enumerate()
        .filter(|(_, shown)| **shown == target)
        .nth(nth)
        .map(|(index, _)| index)
        .expect("such a row shown");
    #[allow(clippy::cast_precision_loss, reason = "a few rows")]
    let y = height * (index as f32 + 0.5);
    rect.min + Vec2::new(rect.width() * 0.4, y)
}

/// The eyedropper's row asking for an object for `node`, in another window than the Outliner's.
fn picking_asker(node: NodeId) -> crate::editors::picking::Asker {
    let window = crate::editors::picking::TEST_WINDOWS[1];
    crate::editors::picking::Asker::in_window(window, WidgetId::new("row"), node)
}

/// An Outliner in a window of its own, frame by frame, the window's operations run after each.
struct Harness {
    session: Session,
    /// The document's generation, as the window counts documents.
    generation: u64,
    /// When the document was made, as its file says.
    made: u64,
    view: View,
    design: DesignSystem,
    styles: Styles,
    state: UiState,
    input: Input,
    items: Vec<ListItem<'static>>,
    rect: Rect,
    /// The top bar, above the rows when it shows.
    bar: Option<Rect>,
    /// The pages a synced viewport shows, sorted.
    pages: Option<Vec<NodeId>>,
    /// Whether the window shows a viewport to sync with.
    viewports: bool,
    /// The preview zone a menu chose last.
    zone: Option<PreviewZone>,
    scene: Scene,
    /// The previews its rows ask for, as the window's.
    previews: Previews,
    /// The eyedropper's session, as the window's content keeps it.
    picking: Picking,
    /// What the document's module offers: the core's unless a test says otherwise.
    capabilities: crate::modules::Capabilities,
}

fn editor() -> EditorId {
    EditorId::from_saved(4)
}

impl Harness {
    fn new(document: Document) -> Self {
        Self::sized(document, 480.0)
    }

    /// An Outliner `height` high.
    fn sized(document: Document, height: f32) -> Self {
        let design = DesignSystem::new(&koebi_tokens::KOEBI).expect("Koebi's schema is valid");
        let mut state = UiState::new();
        state.set_fonts(Fonts::with_embedded());
        let mut input = Input::new();
        input.set_time(Duration::from_secs(1));
        let mut harness = Self {
            session: Session::new(document),
            generation: 0,
            made: 1,
            view: View::default(),
            styles: Styles::resolve(&design),
            design,
            state,
            input,
            items: Vec::new(),
            rect: Rect::from_origin_size(Vec2::ZERO, Vec2::new(320.0, height)),
            bar: None,
            pages: None,
            viewports: true,
            zone: None,
            scene: Scene::new(),
            previews: Previews::default(),
            picking: Picking::default(),
            capabilities: crate::modules::Capabilities::CORE,
        };
        harness.frame();
        harness
    }

    /// The same Outliner with its top bar above it, the rows moved down.
    fn with_bar(mut self) -> Self {
        let height = self.styles.workspace.top_bar_height;
        self.bar = Some(Rect::from_origin_size(
            Vec2::ZERO,
            Vec2::new(self.rect.width(), height),
        ));
        self.rect = self.rect.translate(Vec2::new(0.0, height));
        self.frame();
        self
    }

    fn window(&self) -> Rect {
        self.bar.map_or(self.rect, |bar| self.rect.union(&bar))
    }

    fn frame(&mut self) {
        self.scene.clear();
        self.previews.begin_frame();
        let window = self.window();
        self.state.set_window(window);
        let chosen;
        {
            let mut ui = Ui::new(&mut self.scene, &self.styles, &self.input, &mut self.state);
            // As the window begins its frame, the eyedropper's row in another window.
            let windows = crate::editors::picking::TEST_WINDOWS;
            self.picking.enter(windows[0], self.generation);
            if let Some(bar) = self.bar {
                // As an area draws its top bar.
                let color = ui.styles().workspace.top_bar;
                ui.scene().push_rect(&RectPrimitive::new(bar, color));
                let gap = ui.styles().workspace.top_bar_gap;
                let mut layout = BarLayout::new(bar, gap);
                let id = WidgetId::new("outliner");
                self.picking.target(bar);
                super::bar::show(
                    &mut ui,
                    id,
                    &mut self.view,
                    &mut layout,
                    &self.design,
                    (window, self.viewports),
                );
            }
            // The eyedropper's session picks on the rows, as the window's editors say.
            self.picking.target(self.rect);
            let shown = Shown {
                editor: editor(),
                generation: self.generation,
                created: self.made,
                session: &mut self.session,
                design: &self.design,
                pages: self.pages.as_deref(),
                window,
                previews: &mut self.previews,
                picking: &mut self.picking,
                capabilities: self.capabilities,
            };
            chosen = show(
                &mut ui,
                WidgetId::new("outliner"),
                self.rect,
                &mut self.view,
                shown,
                &mut self.items,
            );
            // As the window ends its frame: a press outside the Outliner ends the session.
            crate::editors::picking::elsewhere(&mut ui, window, &mut self.picking);
        }
        // As the window does after its frame: what a menu chose and the operations triggered
        // run.
        match chosen {
            Some(Chosen::Operation(id)) => {
                crate::operations::run(id, &mut self.session);
            }
            Some(Chosen::Zone(zone)) => self.zone = Some(zone),
            None => {}
        }
        for operation in crate::operations::all() {
            if self.input.triggered(operation.action()) && operation.poll(&self.session) {
                operation.run(&mut self.session);
            }
        }
        self.input.end_frame();
    }

    fn row(&self, target: Target, nth: usize) -> Vec2 {
        let height = rows_height(&self.view, &self.design, &self.styles);
        row_at(&self.view, height, self.rect, target, nth)
    }

    /// The middle of the toggle `slot` places from the end of the first row showing `target`:
    /// 0 for the eye, 1 for the selectable toggle.
    fn toggle(&self, target: Target, slot: f32) -> Vec2 {
        let list = self.styles.list;
        let end = self.rect.max.x - list.padding.max(self.styles.scroll.margin);
        Vec2::new(end - list.row_height * (slot + 0.5), self.row(target, 0).y)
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
            .map(|row| self.view.current().is_selected(row.key))
            .collect()
    }

    fn key(&self, target: Target) -> u64 {
        key(&self.view.rows, target)
    }

    /// Unfolds every row showing `target` in the list in use.
    fn unfold(&mut self, target: Target) {
        let (list, rows, _) = self.view.parts();
        for row in rows.rows().iter().filter(|row| row.target == target) {
            list.set_folded(row.key, false);
        }
        self.frame();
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

//! Tests of the Properties editor (#380): the header's name, the Object tab's Transform and
//! Compositing panels editing the document's active object in undo steps, its steady frames,
//! its labels in every language and its image.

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
    Input, MENU_CHOOSE, MENU_NEXT, Styles, TEXT_CANCEL, TEXT_CONFIRM, Ui, UiState, WidgetId,
};
use koebi_workspace::EditorId;

use super::{Shown, View, ids, show};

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
}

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
        };
        // The first frame measures the panels' content, which the second shows whole.
        harness.frame();
        harness.frame();
        harness
    }

    fn frame(&mut self) {
        self.scene.clear();
        self.state.set_window(self.rect);
        let asked;
        {
            let mut ui = Ui::new(&mut self.scene, &self.styles, &self.input, &mut self.state);
            let shown = Shown {
                editor: EditorId::from_saved(5),
                session: &mut self.session,
                window: self.rect,
            };
            asked = show(&mut ui, ID, self.rect, &self.design, &mut self.view, shown);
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

    /// Clicks the field `id`, types `text` and confirms it.
    fn type_in(&mut self, id: WidgetId, text: &str) {
        self.click(id);
        self.input.typed(text);
        self.frame();
        self.input.trigger(&TEXT_CONFIRM);
        self.frame();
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

#[test]
fn nothing_active_says_so() {
    let (mut document, _) = document(0);
    document.select(Selection::default(), "Select");
    let mut harness = Harness::new(document);
    harness.frame();
    assert!(harness.scene.glyph_count() > 0);
    assert!(harness.state.widget_rect(ID.with(ids::NAME)).is_none());
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(
        count, 0,
        "a steady frame with nothing active allocates nothing"
    );
}

#[test]
fn the_name_is_edited_in_place_in_one_step() {
    let (document, [square, _]) = document(0);
    let mut harness = Harness::new(document);
    let steps = harness.steps();
    harness.type_in(ID.with(ids::NAME), "Tile");
    let name = |harness: &Harness| {
        harness
            .document()
            .graph()
            .node(square)
            .unwrap()
            .name
            .clone()
    };
    assert_eq!(name(&harness), "Tile");
    assert_eq!(harness.steps(), steps + 1);
    assert_eq!(harness.last_step(), Some("Rename"));
    // A name of spaces alone changes nothing.
    harness.type_in(ID.with(ids::NAME), "   ");
    assert_eq!(name(&harness), "Tile");
    assert_eq!(harness.steps(), steps + 1);
    // Renamed elsewhere, the field shows the new name.
    harness
        .session
        .run("Rename", |document| ops::rename(document, square, "Slab"))
        .unwrap();
    harness.frame();
    assert_eq!(harness.view.name.text, "Slab");
}

#[test]
fn the_header_follows_the_active_object_even_through_an_edit() {
    let (document, [square, group]) = document(0);
    let mut harness = Harness::new(document);
    // Another window makes the group active: the header shows its name.
    harness.activate(group);
    assert_eq!(harness.view.name.text, harness.name(group));
    // The square becomes active again while the group's name is edited: the field shows the
    // square's name, and confirming it renames nothing.
    harness.click(ID.with(ids::NAME));
    harness.input.typed("Star");
    harness.frame();
    harness.activate(square);
    assert_eq!(harness.view.name.text, "Square");
    let steps = harness.steps();
    harness.input.trigger(&TEXT_CONFIRM);
    harness.frame();
    assert_eq!(harness.name(square), "Square");
    assert_ne!(harness.name(group), "Star");
    assert_eq!(harness.steps(), steps);
    // Nothing active while its name is edited, then the group: the field shows the group's.
    harness.click(ID.with(ids::NAME));
    harness.input.typed("Star");
    harness.frame();
    harness
        .session
        .select(Owner(99), Selection::default())
        .expect("no gesture runs");
    harness.frame();
    harness.activate(group);
    assert_eq!(harness.view.name.text, harness.name(group));
}

#[test]
fn the_header_shows_the_object_s_kind_as_the_outliner_does() {
    let (document, [square, group]) = document(0);
    let harness = Harness::new(document);
    let kind = |object| super::kind_of(&harness.session, object);
    assert_eq!(kind(square), (koebi_icons::shapes::RECTANGLE, "Rectangle"));
    assert_eq!(kind(group), (koebi_icons::objects::SHAPE_CATEGORY, "Group"));
}

#[test]
fn the_transform_fields_edit_the_placement_in_millimetres() {
    let (document, [square, _]) = document(0);
    let mut harness = Harness::new(document);
    let steps = harness.steps();
    harness.type_in(field(0), "25");
    assert!((harness.local(square).location.x - 25.0).abs() < 1e-9);
    assert_eq!(harness.last_step(), Some("Move"));
    harness.type_in(field(2), "90");
    assert!((harness.local(square).rotation - 90_f64.to_radians()).abs() < 1e-9);
    assert_eq!(harness.last_step(), Some("Rotate"));
    assert_eq!(harness.steps(), steps + 2);
    // A drag is one gesture of the editor, kept as one step.
    let at = harness.rect_of(field(1)).center();
    harness.input.pointer_moved(at);
    harness.frame();
    harness.input.primary_button(true, at);
    harness.frame();
    for step in 1..=5 {
        // As the window feeds it: the position, and the motion a locked pointer reports alone.
        harness.input.pointer_moved_by(Vec2::new(12.0, 0.0));
        harness
            .input
            .pointer_moved(at + Vec2::new(12.0 * step as f32, 0.0));
        harness.frame();
    }
    harness
        .input
        .primary_button(false, at + Vec2::new(60.0, 0.0));
    harness.frame();
    assert!(harness.local(square).location.y > 30.0);
    assert_eq!(harness.steps(), steps + 3);
    assert_eq!(harness.session.owner(), None);
}

#[test]
fn apply_scale_runs_the_operation_of_the_apply_menu() {
    let (document, [square, _]) = document(0);
    let mut harness = Harness::new(document);
    let stretched = Transform {
        scale: Vector::new(2.0, 3.0),
        ..harness.local(square)
    };
    harness
        .session
        .run("Scale", |document| {
            ops::set_transform(document, square, stretched)
        })
        .unwrap();
    harness.frame();
    harness.click(ID.with(ids::TRANSFORM).with(super::object::APPLY));
    let scale = harness.local(square).scale;
    assert!((scale - Vector::new(1.0, 1.0)).length() < 1e-9, "{scale:?}");
    assert_eq!(harness.last_step(), Some("Apply Scale"));
}

#[test]
fn the_compositing_panel_edits_in_one_step_each() {
    let (document, [square, _]) = document(0);
    let mut harness = Harness::new(document);
    let steps = harness.steps();
    harness.click(compositing(super::object::ids::VISIBLE));
    assert_eq!(
        ops::visibility(harness.document(), square).map(|v| v.visible),
        Some(false)
    );
    assert_eq!(harness.last_step(), Some("Hide"));
    harness.type_in(compositing(super::object::ids::OPACITY), "0.5");
    assert_eq!(
        ops::opacity(harness.document(), square).map(|o| o.value),
        Some(0.5)
    );
    assert_eq!(harness.last_step(), Some("Opacity"));
    harness.choose(compositing(super::object::ids::BLEND), 1);
    let blend = ops::entry_of(harness.document(), square).map(|entry| entry.blend);
    assert_eq!(blend, Some(BlendMode::Multiply));
    assert_eq!(harness.last_step(), Some("Blend Mode"));
    assert_eq!(harness.steps(), steps + 3);
    // A path object clips no first child.
    assert!(
        harness
            .state
            .widget_rect(compositing(super::object::ids::CLIP))
            .is_none()
    );
}

#[test]
fn a_group_clips_to_its_first_child_in_one_step() {
    let (document, [_, group]) = document(1);
    let mut harness = Harness::new(document);
    harness.click(compositing(super::object::ids::CLIP));
    assert!(ops::clips_to_first(harness.document(), group));
    assert_eq!(harness.last_step(), Some("Clip to First Child"));
}

#[test]
fn an_opacity_a_link_drives_is_not_edited() {
    let (mut document, [square, _]) = document(0);
    let value = document.add_node(koebi_doc::kinds::float::KIND).unwrap();
    document
        .link(
            SocketRef::new(value, 0),
            SocketRef::new(square, koebi_doc::kinds::path_object::OPACITY.index()),
        )
        .unwrap();
    let mut harness = Harness::new(document);
    let steps = harness.steps();
    // A field of its own value edits its text on a click; the driven one does not.
    harness.click(field(0));
    harness.frame();
    assert!(harness.state.is_editing_text());
    harness.input.trigger(&TEXT_CANCEL);
    harness.frame();
    harness.click(compositing(super::object::ids::OPACITY));
    harness.frame();
    assert!(
        !harness.state.is_editing_text(),
        "a driven field edits nothing"
    );
    harness.type_in(compositing(super::object::ids::OPACITY), "0.5");
    assert_eq!(
        ops::opacity(harness.document(), square).map(|o| o.value),
        Some(1.0)
    );
    assert_eq!(harness.steps(), steps);
}

#[test]
fn a_steady_frame_allocates_nothing() {
    let (document, _) = document(0);
    let mut harness = Harness::new(document);
    for _ in 0..3 {
        harness.frame();
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(
        count, 0,
        "a steady frame of the Object tab allocates nothing"
    );
}

#[test]
fn the_object_tab_cuts_no_label_in_any_language() {
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            let (document, _) = document(1);
            let mut harness = Harness::new(document);
            harness.frame();
            let cut: Vec<_> = harness.state.truncated_labels().collect();
            assert!(cut.is_empty(), "{}: {cut:?}", language.code());
        });
    }
}

/// Renders `harness`'s last frame 320 by 240 and compares it with the golden image `name`.
fn assert_golden(harness: &Harness, name: &str) {
    let Some(gpu) = koebi_testkit::gpu_or_skip(name) else {
        return;
    };
    let mut renderer = koebi_render::Renderer2D::new(&gpu.device, FORMAT).expect("a renderer");
    renderer.set_fonts(Fonts::with_embedded());
    renderer
        .set_icons(koebi_icons::packed())
        .expect("a valid icon set");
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

#[test]
fn the_transform_panel_golden() {
    // A path object, stretched and turned: the header, then the Transform panel.
    let (document, [square, _]) = document(0);
    let mut harness = Harness::sized(document, 240.0);
    let turned = Transform {
        rotation: 30_f64.to_radians(),
        scale: Vector::new(1.5, 1.0),
        ..harness.local(square)
    };
    harness
        .session
        .run("Rotate", |document| {
            ops::set_transform(document, square, turned)
        })
        .unwrap();
    for _ in 0..3 {
        harness.frame();
    }
    assert_golden(&harness, "properties_transform");
}

#[test]
fn the_compositing_panel_golden() {
    // A group half opaque, multiplied, clipping to its first child, its Transform folded.
    let (document, [_, group]) = document(1);
    let mut harness = Harness::sized(document, 240.0);
    harness
        .session
        .run("Compositing", |document| {
            ops::set_opacity(document, group, 0.5)?;
            ops::set_blend(document, group, BlendMode::Multiply)?;
            ops::set_clip_to_first(document, group, true)
        })
        .unwrap();
    harness.view.transform = koebi_ui::CollapsiblePanelState::new(false);
    for _ in 0..3 {
        harness.frame();
    }
    assert!(
        harness
            .state
            .widget_rect(compositing(super::object::ids::CLIP))
            .is_some()
    );
    assert_golden(&harness, "properties_compositing");
}

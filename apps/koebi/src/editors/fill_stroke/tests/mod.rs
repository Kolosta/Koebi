//! Tests of the Fill and Stroke editors (#399): a [`Harness`] showing one in a window of its
//! own; the lead and its rail, the fields across the selection with mixed values, the rail's
//! edits at a place in every selected path object, the New Objects panel, what a selection
//! without a path object shows, steady frames, labels in every language and their images. The
//! edits across the selection are in [`across`].

use std::time::Duration;

use koebi_core::{LinearRgba, Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_doc::kinds::{fill, stroke};
use koebi_doc::ops::{self, PaintFamily, Shape};
use koebi_doc::session::Owner;
use koebi_doc::{Document, NodeId, Selection, Session, Value};
use koebi_geom::Vector;
use koebi_render::Scene;
use koebi_text::Fonts;
use koebi_ui::{Input, ListItem, Styles, TEXT_CONFIRM, Ui, UiState, WidgetId};
use koebi_workspace::EditorId;

use super::new_objects::ids as new_ids;
use super::{Shown, View, ids, lead_of, show};
use crate::canvas::Previews;
use crate::editors::golden::{Framed, assert_golden};
use crate::editors::paint::rail::ids as rail_ids;

mod across;

const ID: WidgetId = WidgetId::new("fill");

const RED: LinearRgba = LinearRgba::new(0.8, 0.1, 0.1, 1.0);
const BLUE: LinearRgba = LinearRgba::new(0.1, 0.2, 0.8, 1.0);

/// A Fill or Stroke editor in a window of its own, frame by frame.
struct Harness {
    session: Session,
    view: View,
    family: PaintFamily,
    design: DesignSystem,
    styles: Styles,
    state: UiState,
    input: Input,
    rect: Rect,
    scene: Scene,
    items: Vec<ListItem<'static>>,
    previews: Previews,
}

impl Harness {
    /// An editor of `family`'s paints of `document`, 320 by `height`.
    fn new(document: Document, family: PaintFamily, height: f32) -> Self {
        let design = DesignSystem::new(&koebi_tokens::KOEBI).expect("Koebi's schema is valid");
        let mut state = UiState::new();
        state.set_fonts(Fonts::with_embedded());
        let mut input = Input::new();
        input.set_time(Duration::from_secs(1));
        let mut harness = Self {
            session: Session::new(document),
            view: View::default(),
            family,
            styles: Styles::resolve(&design),
            design,
            state,
            input,
            rect: Rect::from_origin_size(Vec2::ZERO, Vec2::new(320.0, height)),
            scene: Scene::new(),
            items: Vec::new(),
            previews: Previews::default(),
        };
        // The first frame measures the panels' content, which the second shows whole.
        harness.frame();
        harness.frame();
        harness
    }

    fn frame(&mut self) {
        self.scene.clear();
        self.previews.begin_frame();
        self.state.set_window(self.rect);
        {
            let mut ui = Ui::new(&mut self.scene, &self.styles, &self.input, &mut self.state);
            let shown = Shown {
                editor: EditorId::from_saved(7),
                session: &mut self.session,
                window: self.rect,
                items: &mut self.items,
                previews: &mut self.previews,
            };
            let at = (ID, self.rect);
            show(
                &mut ui,
                at,
                &self.design,
                &mut self.view,
                (shown, self.family),
            );
        }
        self.input.end_frame();
    }

    /// Lets a second go by and draws two frames: the panels slide to their places.
    fn settle(&mut self) {
        self.input
            .set_time(self.input.time() + Duration::from_secs(1));
        self.frame();
        self.frame();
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
        self.settle();
    }

    /// Clicks the field `id`, types `text` and confirms it.
    fn type_in(&mut self, id: WidgetId, text: &str) {
        self.click(id);
        self.input.typed(text);
        self.frame();
        self.input.trigger(&TEXT_CONFIRM);
        self.frame();
        self.settle();
    }

    /// Selects `objects`, the first active, as another window does.
    fn select(&mut self, objects: &[NodeId]) {
        let mut selection = Selection::default();
        selection.extend(objects.iter().copied());
        selection.set_active(objects.first().copied());
        self.session
            .select(Owner(99), selection)
            .expect("no gesture runs");
        self.settle();
    }

    fn document(&self) -> &Document {
        self.session.document()
    }

    fn steps(&self) -> usize {
        self.document().undo_labels().count()
    }

    /// The paints of `object`, bottom first.
    fn paints(&self, object: NodeId) -> Vec<NodeId> {
        ops::paints(self.document(), object).collect()
    }

    /// The own value of input `input` of `node`.
    fn input_of(&self, node: NodeId, input: usize) -> Option<Value> {
        self.document().graph().node(node)?.input(input).cloned()
    }
}

impl Framed for Harness {
    fn frame(&mut self) {
        Harness::frame(self);
    }

    fn parts(&mut self) -> (&Document, &mut Previews) {
        (self.session.document(), &mut self.previews)
    }

    fn scene(&self) -> &Scene {
        &self.scene
    }

    fn design(&self) -> &DesignSystem {
        &self.design
    }
}

/// The id of the part `part` of the rail.
fn rail(part: u64) -> WidgetId {
    ID.with(ids::RAIL).with(part)
}

/// The id of the eye at the end of `paint`'s row.
fn eye(paint: NodeId) -> WidgetId {
    rail(rail_ids::LIST).with(rail_ids::EYES).with(paint.0)
}

/// The id of the chosen paint's field of input `input`.
fn setting(input: usize) -> WidgetId {
    ID.with(ids::CHOSEN).with(input as u64)
}

/// A document of two squares, red and blue, each with a stroke, the blue one's fill half
/// opaque and its stroke 4 wide, and a group of a smaller one: the squares and the group.
fn document() -> (Document, [NodeId; 3]) {
    let (mut document, page) = ops::new_document().unwrap();
    let mut square = |x: f64, color: LinearRgba| {
        let shape = Shape::Rectangle(Vector::new(20.0, 20.0));
        let object = ops::add_shape(&mut document, page.stack, shape).unwrap();
        ops::set_location(&mut document, object, Vector::new(x, 0.0)).unwrap();
        let paint = ops::paints(&document, object).next().unwrap();
        let color = Value::Color(color);
        ops::set_property(&mut document, paint, fill::COLOR.index(), color).unwrap();
        ops::add_stroke(&mut document, object).unwrap();
        object
    };
    let red = square(0.0, RED);
    let blue = square(40.0, BLUE);
    let blue_fill = ops::paints(&document, blue).next().unwrap();
    let half = Value::Float(0.5);
    ops::set_property(&mut document, blue_fill, fill::OPACITY.index(), half).unwrap();
    let blue_stroke = ops::paints(&document, blue).last().unwrap();
    let wide = Value::Float(4.0);
    ops::set_property(&mut document, blue_stroke, stroke::WIDTH.index(), wide).unwrap();
    let shape = Shape::Rectangle(Vector::new(8.0, 8.0));
    let member = ops::add_shape(&mut document, page.stack, shape).unwrap();
    let group = ops::group(&mut document, &[member]).unwrap();
    (document, [red, blue, group])
}

/// A Fill editor (`family` the fills) or a Stroke editor of [`document`] with both squares
/// selected, the red one active.
fn both(family: PaintFamily) -> (Harness, [NodeId; 3]) {
    let (document, objects) = document();
    let mut harness = Harness::new(document, family, 480.0);
    harness.select(&objects[..2]);
    (harness, objects)
}

#[test]
fn the_lead_is_the_active_path_object_else_the_first_path_object_selected() {
    let (document, [red, blue, group]) = document();
    assert_eq!(lead_of(&document, Some(blue), &[red, blue]), Some(blue));
    assert_eq!(
        lead_of(&document, Some(group), &[group, red, blue]),
        Some(red)
    );
    assert_eq!(lead_of(&document, None, &[blue, red]), Some(blue));
    assert_eq!(lead_of(&document, Some(group), &[group]), None);
}

#[test]
fn a_typed_opacity_goes_to_every_selected_fill_in_one_step() {
    let (mut harness, [red, blue, _]) = both(PaintFamily::Fills);
    let fills = [red, blue].map(|object| harness.paints(object)[0]);
    let steps = harness.steps();
    let opacity = fill::OPACITY.index();
    harness.type_in(setting(opacity), "0.25");
    for paint in fills {
        assert_eq!(harness.input_of(paint, opacity), Some(Value::Float(0.25)));
    }
    assert_eq!(harness.steps(), steps + 1);
    // The colors stay each their own.
    let color = fill::COLOR.index();
    assert_eq!(harness.input_of(fills[0], color), Some(Value::Color(RED)));
    assert_eq!(harness.input_of(fills[1], color), Some(Value::Color(BLUE)));
}

#[test]
fn the_rail_lists_the_lead_s_fills_and_adds_mutes_and_removes_at_its_place_everywhere() {
    let (mut harness, [red, blue, _]) = both(PaintFamily::Fills);
    let steps = harness.steps();
    harness.click(rail(rail_ids::ADD));
    // A fill on top of each square's paints, in one step; the lead's chosen.
    let tops = [red, blue].map(|object| *harness.paints(object).last().unwrap());
    for top in tops {
        let is_fill = harness.document().graph().node(top).unwrap().kind().id() == fill::KIND.id;
        assert!(is_fill);
    }
    assert_eq!(harness.steps(), steps + 1);
    assert!(harness.state.widget_rect(eye(tops[0])).is_some());
    assert!(harness.state.widget_rect(eye(tops[1])).is_none());
    // Its eye mutes both, one step.
    harness.click(eye(tops[0]));
    let is_muted = |harness: &Harness, paint| {
        (harness.document().graph().node(paint)).is_some_and(koebi_doc::Node::is_muted)
    };
    assert!(tops.iter().all(|&top| is_muted(&harness, top)));
    assert_eq!(harness.steps(), steps + 2);
    // Removing the chosen one removes both, one step.
    harness.click(rail(rail_ids::REMOVE));
    for (object, top) in [red, blue].into_iter().zip(tops) {
        assert!(!harness.paints(object).contains(&top));
    }
    assert_eq!(harness.steps(), steps + 3);
}

#[test]
fn the_stroke_editor_sets_every_selected_stroke_s_width() {
    let (mut harness, [red, blue, _]) = both(PaintFamily::Strokes);
    let strokes = [red, blue].map(|object| *harness.paints(object).last().unwrap());
    let width = stroke::WIDTH.index();
    harness.type_in(setting(width), "3");
    for paint in strokes {
        assert_eq!(harness.input_of(paint, width), Some(Value::Float(3.0)));
    }
}

#[test]
fn with_nothing_selected_new_objects_take_the_panel_s_style() {
    let (document, _) = document();
    let mut harness = Harness::new(document, PaintFamily::Strokes, 480.0);
    harness.select(&[]);
    let steps = harness.steps();
    let new = |part| ID.with(ids::NEW_OBJECTS).with(part);
    harness.type_in(new(new_ids::WIDTH), "5");
    let stroke = harness.session.context().style.stroke.expect("a stroke");
    assert!((stroke.width - 5.0).abs() < 1e-9);
    // No stroke keeps the width for when it strokes again.
    harness.click(new(new_ids::NONE));
    assert_eq!(harness.session.context().style.stroke, None);
    harness.click(new(new_ids::NONE));
    let again = harness
        .session
        .context()
        .style
        .stroke
        .expect("a stroke again");
    assert!((again.width - 5.0).abs() < 1e-9);
    // The session's style, no step.
    assert_eq!(harness.steps(), steps);
}

#[test]
fn a_selection_without_a_path_object_shows_no_rail() {
    let (document, [_, _, group]) = document();
    let mut harness = Harness::new(document, PaintFamily::Fills, 480.0);
    harness.select(&[group]);
    assert!(harness.state.widget_rect(rail(rail_ids::ADD)).is_none());
    harness.select(&[]);
    let new = ID.with(ids::NEW_OBJECTS).with(new_ids::NONE);
    assert!(harness.state.widget_rect(new).is_some());
}

#[test]
fn a_steady_frame_across_a_selection_allocates_nothing() {
    for family in [PaintFamily::Fills, PaintFamily::Strokes] {
        let (mut harness, _) = both(family);
        for _ in 0..3 {
            harness.frame();
        }
        let (count, ()) = koebi_testkit::allocations(|| harness.frame());
        assert_eq!(
            count, 0,
            "a steady frame of the {family:?} editor allocates"
        );
    }
}

#[test]
fn the_editors_cut_no_label_in_any_language() {
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            for family in [PaintFamily::Fills, PaintFamily::Strokes] {
                let (mut harness, _) = both(family);
                let cut: Vec<_> = harness.state.truncated_labels().collect();
                assert!(cut.is_empty(), "{} {family:?}: {cut:?}", language.code());
                harness.select(&[]);
                let cut: Vec<_> = harness.state.truncated_labels().collect();
                assert!(cut.is_empty(), "{} {family:?}: {cut:?}", language.code());
            }
        });
    }
}

#[test]
fn the_fill_editor_golden() {
    // Two squares: the opacities differ, mixed; the line says how many are edited.
    let (mut harness, _) = both(PaintFamily::Fills);
    harness.rect = Rect::from_origin_size(Vec2::ZERO, Vec2::new(320.0, 240.0));
    harness.settle();
    assert_golden(&mut harness, "fill_editor");
}

#[test]
fn the_stroke_editor_golden() {
    let (mut harness, _) = both(PaintFamily::Strokes);
    harness.rect = Rect::from_origin_size(Vec2::ZERO, Vec2::new(320.0, 240.0));
    harness.settle();
    assert_golden(&mut harness, "stroke_editor");
}

#[test]
fn the_new_objects_panel_golden() {
    let (document, _) = document();
    let mut harness = Harness::new(document, PaintFamily::Strokes, 240.0);
    harness.select(&[]);
    assert_golden(&mut harness, "stroke_editor_new_objects");
}

#[test]
fn the_controls_keep_their_look_during_another_gesture() {
    for family in [PaintFamily::Fills, PaintFamily::Strokes] {
        let (mut harness, _) = both(family);
        harness.settle();
        let rest = format!("{:?}", harness.scene);
        let other = Owner(1);
        harness.session.begin(other, "Hold").expect("none runs");
        harness.settle();
        assert!(
            format!("{:?}", harness.scene) == rest,
            "{family:?}: another gesture changes how the controls look"
        );
    }
}

#[test]
fn new_objects_take_the_panel_s_style_during_another_gesture() {
    let (document, _) = document();
    let mut harness = Harness::new(document, PaintFamily::Strokes, 480.0);
    harness.select(&[]);
    harness.session.begin(Owner(1), "Hold").expect("none runs");
    harness.frame();
    harness.type_in(ID.with(ids::NEW_OBJECTS).with(new_ids::WIDTH), "5");
    let stroke = harness.session.context().style.stroke.expect("a stroke");
    assert!((stroke.width - 5.0).abs() < 1e-9);
}

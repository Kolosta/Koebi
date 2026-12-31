//! Tests of the Strokes & Fills editor (#399): a [`Harness`] showing one in a window of its own;
//! the stack of the lead's paints, its menu adding each kind, removing, muting and moving a
//! stroke under a fill, the chosen paint's panel, what a selection without a path object shows,
//! steady frames, labels in every language and its image.

use std::time::Duration;

use koebi_core::{LinearRgba, Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_doc::kinds::{fill, instanced_fill, stroke};
use koebi_doc::session::Owner;
use koebi_doc::{Document, NodeId, Selection, Session, Value, ops};
use koebi_geom::Vector;
use koebi_render::Scene;
use koebi_text::Fonts;
use koebi_ui::{
    Input, ListItem, MENU_CHOOSE, MENU_NEXT, Styles, TEXT_CONFIRM, Ui, UiState, WidgetId,
};
use koebi_workspace::EditorId;

use super::{View, ids, show};
use crate::canvas::Previews;
use crate::editors::fill_stroke::Shown;
use crate::editors::golden::{Framed, assert_golden};
use crate::editors::paint::rail::{Rail, ids as rail_ids};

const ID: WidgetId = WidgetId::new("strokes and fills");

/// A Strokes & Fills editor in a window of its own, frame by frame.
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
    previews: Previews,
}

impl Harness {
    /// An editor of `document`'s selection, 320 by `height`, `objects` selected, the first
    /// active.
    fn new(document: Document, height: f32, objects: &[NodeId]) -> Self {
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
        };
        harness.select(objects);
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
            show(
                &mut ui,
                (ID, self.rect),
                &self.design,
                &mut self.view,
                shown,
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

    /// Opens the stack's menu of paints and chooses its item `index`, with the keys.
    fn add(&mut self, index: usize) {
        self.click(stack(rail_ids::ADD));
        for _ in 0..=index {
            self.input.trigger(&MENU_NEXT);
            self.frame();
        }
        self.input.trigger(&MENU_CHOOSE);
        self.frame();
        self.settle();
    }

    /// Drags from `from` to `to`, a second after the last.
    fn drag(&mut self, from: Vec2, to: Vec2) {
        self.input
            .set_time(self.input.time() + Duration::from_secs(1));
        self.input.pointer_moved(from);
        self.frame();
        self.input.primary_button(true, from);
        self.frame();
        self.input.pointer_moved(to);
        self.frame();
        self.frame();
        self.input.primary_button(false, to);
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
        // The first frame measures the panels' content, which the next ones show whole.
        self.frame();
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

    /// The paints of `object` the stack lists, top first, as it shows them.
    fn listed(&self, object: NodeId) -> Vec<NodeId> {
        let mut rows: Vec<(f32, NodeId)> = (self.paints(object).into_iter())
            .filter_map(|paint| Some((self.state.widget_rect(eye(paint))?.min.y, paint)))
            .collect();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        rows.dedup_by_key(|(_, paint)| *paint);
        rows.into_iter().map(|(_, paint)| paint).collect()
    }

    /// Where a press on `paint`'s row lands: on its label, before its eye.
    fn row_of(&self, paint: NodeId) -> Vec2 {
        let eye = self.rect_of(eye(paint));
        Vec2::new(eye.min.x - 60.0, eye.center().y)
    }

    /// The paint the stack chose for `object`.
    fn chosen(&self, object: NodeId) -> Option<NodeId> {
        (self.view.rails).chosen(Rail::Stack, self.document(), object)
    }

    /// A press and a release at `at`, a second after the last.
    fn click_at(&mut self, at: Vec2) {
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

    fn is_muted(&self, paint: NodeId) -> bool {
        (self.document().graph().node(paint)).is_some_and(koebi_doc::Node::is_muted)
    }

    /// The kind of node `node`.
    fn kind_of(&self, node: NodeId) -> &str {
        self.document()
            .graph()
            .node(node)
            .expect("a node")
            .kind()
            .id()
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

/// The id of the part `part` of the stack.
fn stack(part: u64) -> WidgetId {
    ID.with(ids::STACK).with(part)
}

/// The id of the eye at the end of `paint`'s row.
fn eye(paint: NodeId) -> WidgetId {
    stack(rail_ids::LIST).with(rail_ids::EYES).with(paint.0)
}

/// The id of the chosen paint's field of input `input`.
fn setting(input: usize) -> WidgetId {
    ID.with(ids::CHOSEN).with(input as u64)
}

/// A document of two squares, each with its fill and a stroke above it, and a group of a
/// smaller one: the squares, their fills and strokes, and the group.
fn document() -> (Document, [NodeId; 3], [[NodeId; 2]; 2]) {
    let (mut document, page) = ops::new_document().unwrap();
    let mut square = |x: f64| {
        let shape = ops::Shape::Rectangle(Vector::new(20.0, 20.0));
        let object = ops::add_shape(&mut document, page.stack, shape).unwrap();
        ops::set_location(&mut document, object, Vector::new(x, 0.0)).unwrap();
        let fill = ops::paints(&document, object).next().unwrap();
        let color = Value::Color(LinearRgba::new(0.8, 0.1, 0.1, 1.0));
        ops::set_property(&mut document, fill, fill::COLOR.index(), color).unwrap();
        let stroke = ops::add_stroke(&mut document, object).unwrap();
        (object, [fill, stroke])
    };
    let (red, red_paints) = square(0.0);
    let (blue, blue_paints) = square(40.0);
    let shape = ops::Shape::Rectangle(Vector::new(8.0, 8.0));
    let member = ops::add_shape(&mut document, page.stack, shape).unwrap();
    let group = ops::group(&mut document, &[member]).unwrap();
    (document, [red, blue, group], [red_paints, blue_paints])
}

#[test]
fn the_stack_lists_every_paint_of_the_lead_top_first() {
    let (document, [red, blue, group], [[fill, stroke], _]) = document();
    // The group active: the first path object selected leads.
    let harness = Harness::new(document, 480.0, &[group, red, blue]);
    assert_eq!(harness.listed(red), [stroke, fill]);
    assert_eq!(harness.listed(blue), []);
}

#[test]
fn the_menu_adds_each_kind_of_paint_on_top_of_the_lead_alone_and_chooses_it() {
    let (document, [red, blue, _], _) = document();
    let mut harness = Harness::new(document, 480.0, &[red, blue]);
    let others = harness.paints(blue);
    let steps = harness.steps();
    let kinds = [fill::KIND.id, instanced_fill::KIND.id, stroke::KIND.id];
    for (index, kind) in kinds.into_iter().enumerate() {
        harness.add(index);
        let top = *harness.paints(red).last().expect("a paint");
        assert_eq!(harness.kind_of(top), kind);
        assert_eq!(harness.steps(), steps + index + 1);
        // Chosen: its panel shows below.
        assert_eq!(harness.listed(red).first(), Some(&top));
        assert_eq!(harness.chosen(red), Some(top));
        // A field of its kind's own: a fill's rule, an instanced fill's X spacing, a stroke's
        // width.
        let own = match index {
            0 => setting(fill::RULE.index()),
            1 => setting(instanced_fill::SPACING.index()).with(0),
            _ => setting(stroke::WIDTH.index()),
        };
        assert!(harness.state.widget_rect(own).is_some(), "{kind}");
    }
    assert_eq!(harness.paints(blue), others);
}

#[test]
fn the_chosen_paint_is_removed_muted_and_edited() {
    let (document, [red, ..], [[fill, stroke], _]) = document();
    let mut harness = Harness::new(document, 480.0, &[red]);
    let steps = harness.steps();
    // The top paint is chosen: the stroke; its width is typed.
    let width = stroke::WIDTH.index();
    harness.type_in(setting(width), "6");
    let own = harness
        .document()
        .graph()
        .node(stroke)
        .unwrap()
        .input(width)
        .cloned();
    assert_eq!(own, Some(Value::Float(6.0)));
    harness.click(eye(fill));
    assert!(harness.is_muted(fill));
    harness.click(stack(rail_ids::REMOVE));
    assert_eq!(harness.paints(red), [fill]);
    assert_eq!(harness.steps(), steps + 3);
    assert_eq!(
        harness.document().undo_labels().last(),
        Some("Remove Stroke")
    );
    // The top paint left is chosen, its panel below.
    assert_eq!(harness.chosen(red), Some(fill));
    assert!(
        harness
            .state
            .widget_rect(setting(fill::RULE.index()))
            .is_some()
    );
}

#[test]
fn a_click_on_an_item_of_the_menu_adds_it_alone() {
    let (document, [red, ..], [[fill, stroke], _]) = document();
    let mut harness = Harness::new(document, 480.0, &[red]);
    let steps = harness.steps();
    // The menu opens below +, its first item over −, which the click does not reach.
    let remove = harness.rect_of(stack(rail_ids::REMOVE)).center();
    harness.click(stack(rail_ids::ADD));
    harness.click_at(remove);
    let paints = harness.paints(red);
    assert_eq!(paints.len(), 3);
    assert_eq!(paints[..2], [fill, stroke]);
    assert_eq!(harness.kind_of(paints[2]), fill::KIND.id);
    assert_eq!(harness.steps(), steps + 1);
    // + again opens it, and again closes it, adding nothing.
    harness.click(stack(rail_ids::ADD));
    harness.click(stack(rail_ids::ADD));
    assert_eq!(harness.paints(red).len(), 3);
    assert_eq!(harness.steps(), steps + 1);
}

#[test]
fn the_menu_closes_with_the_stack_and_stays_closed() {
    let (document, [red, _, group], _) = document();
    let mut harness = Harness::new(document, 480.0, &[red]);
    harness.click(stack(rail_ids::ADD));
    assert!(harness.view.rails.is_adding());
    harness.select(&[group]);
    harness.select(&[red]);
    assert!(!harness.view.rails.is_adding());
}

#[test]
fn a_stroke_dragged_under_the_fill_paints_first() {
    let (document, [red, ..], [[fill, stroke], _]) = document();
    let mut harness = Harness::new(document, 480.0, &[red]);
    let steps = harness.steps();
    let from = harness.row_of(stroke);
    let under = harness.rect_of(eye(fill));
    harness.drag(from, Vec2::new(from.x, under.max.y - 2.0));
    assert_eq!(harness.paints(red), [stroke, fill]);
    assert_eq!(harness.listed(red), [fill, stroke]);
    assert_eq!(harness.steps(), steps + 1);
}

#[test]
fn without_a_path_object_a_line_says_so() {
    let (document, [_, _, group], _) = document();
    let mut harness = Harness::new(document, 480.0, &[group]);
    assert!(harness.state.widget_rect(stack(rail_ids::ADD)).is_none());
    harness.select(&[]);
    assert!(harness.state.widget_rect(stack(rail_ids::ADD)).is_none());
}

#[test]
fn steady_frames_allocate_nothing() {
    let (document, [red, blue, group], _) = document();
    let mut harness = Harness::new(document, 480.0, &[red, blue]);
    for (objects, screen) in [
        (&[red, blue][..], "a stack"),
        (&[red][..], "the menu open"),
        (&[group][..], "no path object"),
        (&[][..], "nothing selected"),
    ] {
        harness.select(objects);
        if screen == "the menu open" {
            harness.click(stack(rail_ids::ADD));
        }
        for _ in 0..3 {
            harness.frame();
        }
        let (count, ()) = koebi_testkit::allocations(|| harness.frame());
        assert_eq!(count, 0, "a steady frame of {screen} allocates");
    }
}

#[test]
fn the_editor_cuts_no_label_in_any_language() {
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            let (document, [red, _, group], _) = document();
            let mut harness = Harness::new(document, 480.0, &[red]);
            harness.click(stack(rail_ids::ADD));
            let cut: Vec<_> = harness.state.truncated_labels().collect();
            assert!(cut.is_empty(), "{}: {cut:?}", language.code());
            harness.select(&[group]);
            let cut: Vec<_> = harness.state.truncated_labels().collect();
            assert!(cut.is_empty(), "{}: {cut:?}", language.code());
        });
    }
}

#[test]
fn the_strokes_and_fills_editor_golden() {
    let (document, [red, ..], _) = document();
    let mut harness = Harness::new(document, 240.0, &[red]);
    assert_golden(&mut harness, "strokes_and_fills_editor");
}

#[test]
fn the_strokes_and_fills_menu_golden() {
    let (document, [red, ..], _) = document();
    let mut harness = Harness::new(document, 240.0, &[red]);
    harness.click(stack(rail_ids::ADD));
    assert_golden(&mut harness, "strokes_and_fills_menu");
}

#[test]
fn the_controls_keep_their_look_during_another_gesture() {
    let (document, [red, blue, _], _) = document();
    let mut harness = Harness::new(document, 480.0, &[red, blue]);
    harness.settle();
    let rest = format!("{:?}", harness.scene);
    let other = Owner(1);
    harness.session.begin(other, "Hold").expect("none runs");
    harness.settle();
    assert!(
        format!("{:?}", harness.scene) == rest,
        "another gesture changes how the controls look"
    );
}

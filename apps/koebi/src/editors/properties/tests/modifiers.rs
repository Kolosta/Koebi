//! The Modifiers tab: Add Modifier, each panel's eye, cross and grip, a Boolean's operand and
//! the modifiers' fields, each change one undo step; its image.

use koebi_doc::NodeKind;
use koebi_doc::kinds::{
    boolean, offset, rotate_geometry, scale_geometry, transform_geometry, translate_geometry,
};

use super::super::Tab;
use super::super::modifiers::{ids as modifier_ids, part};
use super::transform_modifier::{a_move, set_transform};
use super::*;

/// The id of the Modifiers tab's part `part`.
pub(super) fn modifiers(part: u64) -> WidgetId {
    ID.with(ids::MODIFIERS).with(part)
}

/// The id of `modifier`'s panel: its header.
pub(super) fn panel(modifier: NodeId) -> WidgetId {
    modifiers(modifier_ids::PANELS).with(modifier.0)
}

/// The id of the part `part` of `modifier`'s panel.
pub(super) fn of(modifier: NodeId, part: u64) -> WidgetId {
    panel(modifier).with(part)
}

/// The id of `modifier`'s field of input `input`.
pub(super) fn input(modifier: NodeId, input: usize) -> WidgetId {
    of(modifier, part::FIELDS).with(input as u64)
}

/// The id of the button `index` of the row of the object `modifier` reads (a Boolean's
/// operand, an Along Path's content): its name, From Selection, clear.
pub(super) fn picked(modifier: NodeId, index: u64) -> WidgetId {
    of(modifier, part::PICKED).with(index)
}

/// The square of [`document`] with a circle beside it, modifiers of `kinds` added to the
/// square, in an editor `height` high showing the Modifiers tab: the editor, the square, the
/// circle and the modifiers, in the order they apply.
pub(super) fn modified(
    kinds: &[&'static NodeKind],
    height: f32,
) -> (Harness, NodeId, NodeId, Vec<NodeId>) {
    let (mut document, [square, _]) = document(0);
    let page = ops::pages(&document).next().expect("a page");
    let stack = ops::page_stack(&document, page).expect("a stack");
    let circle = ops::add_shape(
        &mut document,
        stack,
        Shape::Ellipse(Vector::new(12.0, 12.0)),
    )
    .unwrap();
    ops::rename(&mut document, circle, "Circle").unwrap();
    let added = (kinds.iter())
        .map(|kind| ops::add_modifier(&mut document, square, kind).unwrap())
        .collect();
    let mut selection = Selection::default();
    selection.select(square);
    document.select(selection, "Select");
    let mut harness = Harness::with_bar(document, height);
    harness.show_tab(Tab::Modifiers);
    (harness, square, circle, added)
}

impl Harness {
    /// `object`'s modifiers, in the order they apply.
    pub(super) fn modifiers(&self, object: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        ops::modifiers_into(self.document(), object, &mut out);
        out
    }

    /// Lets frames go by a second later: what slides or folds comes to rest.
    pub(super) fn settle(&mut self) {
        self.input
            .set_time(self.input.time() + Duration::from_secs(1));
        self.frame();
        self.frame();
    }
}

/// The place of `kind` in Add Modifier's menu.
fn offered(kind: &NodeKind) -> usize {
    (ops::MODIFIERS.iter())
        .position(|modifier| modifier.id == kind.id)
        .expect("a modifier's kind")
}

#[test]
fn the_modifiers_tab_shows_for_a_path_object_and_stays_chosen_through_another() {
    let (document, [square, group]) = document(0);
    let mut harness = Harness::with_bar(document, 360.0);
    // Choosing a tab is no step.
    let steps = harness.steps();
    harness.show_tab(Tab::Modifiers);
    assert_eq!(harness.steps(), steps);
    assert_eq!(harness.view.saved().tab, Tab::Modifiers);
    let add = modifiers(modifier_ids::ADD);
    assert!(harness.state.widget_rect(add).is_some());
    assert!(harness.state.widget_rect(field(0)).is_none());
    // A group has no geometry of its own: its Object tab shows, the choice staying.
    harness.activate(group);
    assert!(harness.state.widget_rect(add).is_none());
    assert!(harness.state.widget_rect(field(0)).is_some());
    assert_eq!(harness.view.saved().tab, Tab::Modifiers);
    harness.activate(square);
    assert!(harness.state.widget_rect(add).is_some());
}

#[test]
fn add_modifier_adds_the_kind_chosen_last_in_one_step() {
    let (mut harness, square, _, _) = modified(&[], 480.0);
    let steps = harness.steps();
    harness.choose(modifiers(modifier_ids::ADD), offered(boolean::KIND));
    let [boolean] = harness.modifiers(square)[..] else {
        panic!("one modifier added");
    };
    assert_eq!(
        harness
            .document()
            .graph()
            .node(boolean)
            .map(|node| node.kind().id()),
        Some(boolean::KIND.id)
    );
    assert_eq!(harness.steps(), steps + 1);
    assert_eq!(harness.last_step(), Some("Add Modifier"));
    harness.choose(modifiers(modifier_ids::ADD), offered(offset::KIND));
    let chain = harness.modifiers(square);
    assert_eq!(chain.len(), 2);
    assert_eq!(chain[0], boolean);
    // Their panels, open, top first in the order they apply.
    harness.frame();
    let (first, second) = (
        harness.rect_of(panel(chain[0])),
        harness.rect_of(panel(chain[1])),
    );
    assert!(first.max.y < second.min.y);
    assert!(
        harness
            .state
            .widget_rect(input(chain[1], offset::DISTANCE.index()))
            .is_some()
    );
}

#[test]
fn the_eye_disables_a_modifier_and_enables_it_again_in_one_step_each() {
    let (mut harness, _, _, added) = modified(&[offset::KIND], 480.0);
    let grown = added[0];
    let steps = harness.steps();
    let is_muted = |harness: &Harness| {
        (harness.document().graph().node(grown)).is_some_and(koebi_doc::Node::is_muted)
    };
    harness.click(of(grown, part::EYE));
    assert!(is_muted(&harness));
    assert_eq!(harness.last_step(), Some("Disable Modifier"));
    // Its panel stays, its fields too.
    assert!(
        harness
            .state
            .widget_rect(input(grown, offset::DISTANCE.index()))
            .is_some()
    );
    harness.click(of(grown, part::EYE));
    assert!(!is_muted(&harness));
    assert_eq!(harness.last_step(), Some("Enable Modifier"));
    assert_eq!(harness.steps(), steps + 2);
}

#[test]
fn the_cross_removes_a_modifier_in_one_step_the_others_keeping_their_folds() {
    let (mut harness, square, _, added) = modified(&[offset::KIND, boolean::KIND], 480.0);
    let [grown, cut] = added[..] else {
        unreachable!()
    };
    // The Boolean folded: a click on its header.
    harness.click(panel(cut));
    harness.settle();
    assert!(harness.state.widget_rect(picked(cut, 0)).is_none());
    let steps = harness.steps();
    harness.click(of(grown, part::REMOVE));
    assert_eq!(harness.modifiers(square), [cut]);
    assert_eq!(harness.steps(), steps + 1);
    assert_eq!(harness.last_step(), Some("Remove Modifier"));
    harness.settle();
    assert!(harness.state.widget_rect(panel(grown)).is_none());
    assert!(
        harness.state.widget_rect(picked(cut, 0)).is_none(),
        "it stays folded"
    );
}

#[test]
fn a_drag_of_a_grip_moves_its_modifier_the_others_sliding_out_of_its_way() {
    let kinds = [transform_geometry::KIND, boolean::KIND, offset::KIND];
    let (mut harness, square, _, added) = modified(&kinds, 900.0);
    let [moved, cut, grown] = added[..] else {
        unreachable!()
    };
    let steps = harness.steps();
    let first = harness.rect_of(panel(moved));
    let second = harness.rect_of(panel(cut));
    let grip = harness.rect_of(of(moved, part::GRIP)).center();
    harness.input.pointer_moved(grip);
    harness.frame();
    harness.input.primary_button(true, grip);
    harness.frame();
    // Past the last one's middle: the others slide up into the place it leaves.
    let last = harness.rect_of(panel(grown));
    harness
        .input
        .pointer_moved(Vec2::new(grip.x, last.max.y + 300.0));
    // The frame that finds where it lands, then the one the others start sliding in.
    harness.frame();
    harness.frame();
    harness.settle();
    assert_eq!(
        harness.modifiers(square),
        [moved, cut, grown],
        "not moved yet"
    );
    let slid = harness.rect_of(panel(cut));
    assert!(
        (slid.min.y - first.min.y).abs() < 0.5,
        "{slid:?} against {first:?}"
    );
    assert!(harness.rect_of(panel(moved)).min.y > second.min.y);
    harness
        .input
        .primary_button(false, Vec2::new(grip.x, last.max.y + 300.0));
    harness.frame();
    assert_eq!(harness.modifiers(square), [cut, grown, moved]);
    assert_eq!(harness.steps(), steps + 1);
    assert_eq!(harness.last_step(), Some("Move Modifier"));
    // At rest in their new order at once.
    harness.frame();
    assert!((harness.rect_of(panel(cut)).min.y - first.min.y).abs() < 0.5);
}

#[test]
fn the_controls_wait_while_a_gesture_runs_and_a_shared_stack_keeps_its_order() {
    let kinds = [transform_geometry::KIND, offset::KIND];
    let (mut harness, square, circle, added) = modified(&kinds, 600.0);
    let [moved, grown] = added[..] else {
        unreachable!()
    };
    // Where the controls lie: while they wait, they take no pointer.
    let eye = harness.rect_of(of(grown, part::EYE)).center();
    let cross = harness.rect_of(of(grown, part::REMOVE)).center();
    let add = harness.rect_of(modifiers(modifier_ids::ADD)).center();
    let grip = harness.rect_of(of(moved, part::GRIP)).center();
    let below = harness.rect_of(panel(grown)).max.y + 200.0;
    let held = harness.hold_elsewhere();
    let steps = harness.steps();
    harness.click_at(eye);
    harness.click_at(cross);
    harness.click_at(add);
    for _ in 0..=offered(offset::KIND) {
        harness.input.trigger(&MENU_NEXT);
        harness.frame();
    }
    harness.input.trigger(&MENU_CHOOSE);
    harness.frame();
    drag_grip(&mut harness, grip, below);
    assert_eq!(harness.modifiers(square), [moved, grown]);
    assert_eq!(harness.steps(), steps);
    harness.session.cancel(held);
    harness.frame();
    // The circle's geometry is the offset's too: the stack keeps its order.
    let result = SocketRef::new(grown, offset::RESULT.index());
    let geometry = SocketRef::new(circle, koebi_doc::kinds::path_object::GEOMETRY.index());
    harness
        .session
        .run("Share", |document| {
            document.link(result, geometry).map(drop)
        })
        .expect("linked");
    harness.frame();
    drag_grip(&mut harness, grip, below);
    assert_eq!(harness.modifiers(square), [moved, grown]);
}

/// Drags the grip at `grip` down to `y`, a second after the last.
pub(super) fn drag_grip(harness: &mut Harness, grip: Vec2, y: f32) {
    harness
        .input
        .set_time(harness.input.time() + Duration::from_secs(1));
    harness.input.pointer_moved(grip);
    harness.frame();
    harness.input.primary_button(true, grip);
    harness.frame();
    harness.input.pointer_moved(Vec2::new(grip.x, y));
    harness.frame();
    harness.input.primary_button(false, Vec2::new(grip.x, y));
    harness.frame();
    harness.frame();
}

#[test]
fn a_boolean_takes_its_operand_from_its_list_or_the_eyedropper_and_clears_it() {
    let (mut harness, square, circle, added) = modified(&[boolean::KIND], 480.0);
    let cut = added[0];
    // Nothing to clear.
    let steps = harness.steps();
    harness.click(picked(cut, 2));
    assert_eq!(harness.steps(), steps);
    // The eyedropper: pressed again, it gives up.
    harness.click(picked(cut, 1));
    assert!(harness.picking.is_picking());
    harness.click(picked(cut, 1));
    assert!(!harness.picking.is_picking());
    // It refuses the square, whose geometry comes from the Boolean, and takes the circle.
    assert!(!harness.eyedrop(picked(cut, 1), square));
    assert!(harness.picking.pick(circle));
    harness.frame();
    assert_eq!(ops::operand_of(harness.document(), cut), Some(circle));
    assert_eq!(harness.last_step(), Some("Set Operand"));
    harness.click(picked(cut, 2));
    assert_eq!(ops::operand_of(harness.document(), cut), None);
    assert_eq!(harness.steps(), steps + 2);
    // Its list offers the path objects whose geometry does not come from it: the circle, not
    // the square.
    harness.click(picked(cut, 0));
    let found = harness.view.modifiers.found(cut);
    assert!(
        found.contains(&circle) && !found.contains(&square),
        "{found:?}"
    );
    harness.input.trigger(&MENU_CLOSE);
    harness.frame();
    harness.pick(picked(cut, 0), "CIR");
    assert_eq!(ops::operand_of(harness.document(), cut), Some(circle));
    assert_eq!(harness.steps(), steps + 3);
    // Searching nothing found, Enter chooses nothing.
    harness.click(picked(cut, 2));
    harness.pick(picked(cut, 0), "hexagon");
    assert_eq!(ops::operand_of(harness.document(), cut), None);
}

#[test]
fn a_modifier_s_fields_edit_it_in_one_step_each_the_miter_limit_for_mitered_joins() {
    let kinds = [transform_geometry::KIND, offset::KIND];
    let (mut harness, _, _, added) = modified(&kinds, 900.0);
    let [moved, grown] = added[..] else {
        unreachable!()
    };
    // The transform's translation x: under its input, its axis.
    let translation = transform_geometry::TRANSLATION.index();
    let steps = harness.steps();
    harness.type_in(input(moved, translation).with(0), "12");
    assert_eq!(
        (harness.document().graph().node(moved)).and_then(|node| node.input(translation)),
        Some(&koebi_doc::Value::Vector(Vector::new(12.0, 0.0)))
    );
    assert_eq!(harness.steps(), steps + 1);
    // Round joins by default: no miter limit, until the joins are mitered.
    let limit = input(grown, offset::MITER_LIMIT.index());
    assert!(harness.state.widget_rect(limit).is_none());
    harness.choose(input(grown, offset::JOIN.index()), 0);
    assert!(harness.state.widget_rect(limit).is_some());
    harness.type_in(input(grown, offset::DISTANCE.index()), "-2");
    assert_eq!(
        (harness.document().graph().node(grown))
            .and_then(|node| node.input(offset::DISTANCE.index()))
            .cloned(),
        Some(koebi_doc::Value::Float(-2.0))
    );
    assert_eq!(harness.steps(), steps + 3);
}

#[test]
fn a_steady_frame_of_the_modifiers_tab_allocates_nothing() {
    let kinds = [transform_geometry::KIND, boolean::KIND, offset::KIND];
    let (mut harness, _, _, added) = modified(&kinds, 900.0);
    harness.frame();
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(count, 0, "a steady frame of the Modifiers tab allocated");
    // A grip held still, the others slid out of its way.
    let grip = harness.rect_of(of(added[0], part::GRIP)).center();
    harness.input.pointer_moved(grip);
    harness.frame();
    harness.input.primary_button(true, grip);
    harness.frame();
    harness.input.pointer_moved(grip + Vec2::new(0.0, 120.0));
    harness.frame();
    harness.frame();
    harness.settle();
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(count, 0, "a frame with a grip held allocated");
    harness
        .input
        .primary_button(false, grip + Vec2::new(0.0, 120.0));
    harness.frame();
}

#[test]
fn the_modifiers_tab_cuts_no_label_in_any_language() {
    let kinds = [
        transform_geometry::KIND,
        translate_geometry::KIND,
        rotate_geometry::KIND,
        scale_geometry::KIND,
        boolean::KIND,
        offset::KIND,
    ];
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            let (mut harness, _, _, added) = modified(&kinds, 1200.0);
            // Every detail shown: a transform set, mitered joins.
            set_transform(&mut harness, added[0], a_move());
            harness.choose(input(added[5], offset::JOIN.index()), 0);
            let cut: Vec<_> = harness.state.truncated_labels().collect();
            assert!(cut.is_empty(), "{}: {cut:?}", language.code());
        });
    }
}

#[test]
fn the_modifiers_tab_golden() {
    // A muted Transform folded, a Boolean cutting the circle out, an Offset below.
    let kinds = [transform_geometry::KIND, boolean::KIND, offset::KIND];
    let (mut harness, _, circle, added) = modified(&kinds, 240.0);
    let [moved, cut, _] = added[..] else {
        unreachable!()
    };
    harness
        .session
        .run("Set up", |document| {
            ops::set_muted(document, moved, true)?;
            ops::set_operand(document, cut, Some(circle))
        })
        .expect("set up");
    harness.click(panel(moved));
    harness.input.pointer_moved(Vec2::new(-10.0, -10.0));
    harness.settle();
    assert_golden(&mut harness, "properties_modifiers");
}

#[test]
fn a_lifted_modifier_whose_place_changes_under_it_is_let_go() {
    // The lift was kept by its place, which named another modifier once one above it went.
    let kinds = [transform_geometry::KIND, boolean::KIND, offset::KIND];
    let (mut harness, square, _, added) = modified(&kinds, 900.0);
    let [first, lifted, last] = added[..] else {
        unreachable!()
    };
    let grip = harness.rect_of(of(lifted, part::GRIP)).center();
    harness.input.pointer_moved(grip);
    harness.frame();
    harness.input.primary_button(true, grip);
    harness.frame();
    // Up a little: not far enough to pass the first one's middle.
    let held = grip - Vec2::new(0.0, 100.0);
    harness.input.pointer_moved(held);
    harness.frame();
    harness.frame();
    // The first one removed meanwhile, as an undo or another editor does.
    harness
        .session
        .run("Remove", |document| {
            ops::remove_modifier(document, square, first)
        })
        .expect("removed");
    let steps = harness.steps();
    harness.frame();
    let shown = harness.rect_of(panel(last)).min.y;
    harness.input.primary_button(false, held);
    harness.frame();
    harness.settle();
    // Nothing floated at the pointer, nothing moved.
    assert_eq!(harness.modifiers(square), [lifted, last]);
    assert_eq!(harness.steps(), steps);
    assert!((harness.rect_of(panel(last)).min.y - shown).abs() < 0.5);
}

#[test]
fn the_panels_of_what_moves_geometry_one_way_golden() {
    // A Translate folded, a Rotate and a Scale open.
    let kinds = [
        translate_geometry::KIND,
        rotate_geometry::KIND,
        scale_geometry::KIND,
    ];
    let (mut harness, _, _, added) = modified(&kinds, 240.0);
    harness.click(panel(added[0]));
    harness.input.pointer_moved(Vec2::new(-10.0, -10.0));
    harness.settle();
    assert_golden(&mut harness, "properties_moving_modifiers");
}

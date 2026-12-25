//! The Modifiers tab: Add Modifier, each panel's eye, cross and grip, a Boolean's operand and
//! the modifiers' fields, each change one undo step; its image.

use koebi_doc::NodeKind;
use koebi_doc::kinds::{boolean, offset, transform_geometry};

use super::super::Tab;
use super::super::modifiers::{ids as modifier_ids, part};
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
    harness.choose(modifiers(modifier_ids::ADD), 1);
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
    harness.choose(modifiers(modifier_ids::ADD), 2);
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
    // Where the grip lies: a grip that cannot drag takes no pointer.
    let grip = harness.rect_of(of(moved, part::GRIP)).center();
    let below = harness.rect_of(panel(grown)).max.y + 200.0;
    let held = Owner(99);
    harness
        .session
        .begin(held, "Hold")
        .expect("no gesture runs");
    harness.frame();
    let steps = harness.steps();
    harness.click(of(grown, part::EYE));
    harness.click(of(grown, part::REMOVE));
    harness.choose(modifiers(modifier_ids::ADD), 0);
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
fn a_boolean_takes_its_operand_from_the_selection_or_its_list_and_clears_it() {
    let (mut harness, square, circle, added) = modified(&[boolean::KIND], 480.0);
    let cut = added[0];
    // Nothing else selected: nothing to take, nothing to clear.
    let steps = harness.steps();
    harness.click(picked(cut, 1));
    harness.click(picked(cut, 2));
    assert_eq!(harness.steps(), steps);
    // The circle selected too, the square active.
    let mut selection = Selection::default();
    selection.select(circle);
    selection.select(square);
    harness
        .session
        .select(Owner(99), selection)
        .expect("no gesture runs");
    harness.frame();
    // Selecting is a step of its own.
    let steps = harness.steps();
    harness.click(picked(cut, 1));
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
    // The transform's location x: under its input, its part and its axis.
    let location = input(moved, transform_geometry::TRANSFORM.index())
        .with(0)
        .with(0);
    let steps = harness.steps();
    harness.type_in(location, "12");
    let affine = match harness
        .document()
        .graph()
        .node(moved)
        .and_then(|node| node.input(transform_geometry::TRANSFORM.index()))
    {
        Some(koebi_doc::Value::Transform(affine)) => *affine,
        other => panic!("a transform: {other:?}"),
    };
    assert!((affine.decompose().transform.location.x - 12.0).abs() < 1e-9);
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
    let kinds = [transform_geometry::KIND, boolean::KIND, offset::KIND];
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            let (mut harness, _, _, added) = modified(&kinds, 900.0);
            // Every detail shown: mitered joins.
            harness.choose(input(added[2], offset::JOIN.index()), 0);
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

/// The transform of Transform modifier `modifier`.
fn transform_of(harness: &Harness, modifier: NodeId) -> koebi_geom::Affine {
    match (harness.document().graph().node(modifier))
        .and_then(|node| node.input(transform_geometry::TRANSFORM.index()))
    {
        Some(koebi_doc::Value::Transform(affine)) => *affine,
        other => panic!("a transform: {other:?}"),
    }
}

/// Whether the linear parts of `affine` are `expected` (a, b, c, d) within a hair.
fn is_linear(affine: koebi_geom::Affine, expected: [f64; 4]) -> bool {
    (affine.coefficients.iter().zip(expected)).all(|(found, wanted)| (found - wanted).abs() < 1e-9)
}

#[test]
fn a_transform_s_parts_read_as_they_were_written_mirrored_turned_or_flat() {
    // The fields read the parts back from the matrix, which writes a mirror as a half turn and
    // loses the turn of a flat scale.
    let (mut harness, _, _, added) = modified(&[transform_geometry::KIND], 900.0);
    let moved = added[0];
    let key = input(moved, transform_geometry::TRANSFORM.index());
    let (rotation, scale_x) = (key.with(1), key.with(2).with(0));
    harness.type_in(scale_x, "-1");
    harness.type_in(rotation, "90");
    // Mirrored along x, then turned a quarter: x goes to (0, -1), y to (-1, 0).
    let mirrored = [0.0, -1.0, -1.0, 0.0];
    let found = transform_of(&harness, moved);
    assert!(is_linear(found, mirrored), "{found:?}");
    // Flat, then whole again: the turn and the mirror stay.
    harness.type_in(scale_x, "0");
    harness.type_in(scale_x, "-1");
    let found = transform_of(&harness, moved);
    assert!(is_linear(found, mirrored), "{found:?}");
}

#[test]
fn a_transform_s_scale_dragged_below_zero_holds_still() {
    // Each frame read the mirror back as a half turn, and the drag wrote it flipped again.
    let (mut harness, _, _, added) = modified(&[transform_geometry::KIND], 900.0);
    let moved = added[0];
    let scale_x = input(moved, transform_geometry::TRANSFORM.index())
        .with(2)
        .with(0);
    let mut at = harness.rect_of(scale_x).center();
    harness.input.pointer_moved(at);
    harness.frame();
    harness.input.primary_button(true, at);
    harness.frame();
    // Leftwards until the scale goes below zero.
    for _ in 0..400 {
        // As the window feeds it: the position, and the motion a locked pointer reports alone.
        at.x -= 10.0;
        harness.input.pointer_moved_by(Vec2::new(-10.0, 0.0));
        harness.input.pointer_moved(at);
        harness.frame();
        if transform_of(&harness, moved).coefficients[0] < 0.0 {
            break;
        }
    }
    let dragged = transform_of(&harness, moved);
    assert!(dragged.coefficients[0] < 0.0, "{dragged:?}");
    // Held still: it stays mirrored, frame after frame.
    for _ in 0..3 {
        harness.frame();
        assert_eq!(transform_of(&harness, moved), dragged);
    }
    harness.input.primary_button(false, at);
    harness.frame();
    assert_eq!(transform_of(&harness, moved), dragged);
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

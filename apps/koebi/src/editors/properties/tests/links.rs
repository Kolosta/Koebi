//! Rows of inputs a link drives: below the dimmed field, across the columns, where the value
//! comes from on a button selecting the object holding it, and a square unlinking the input,
//! keeping the value, in one step; a source no object holds, dimmed; the Object tab's driven
//! location and opacity, and the space a link gives above them, cleared keeping the object in
//! place; steady frames, labels in every language, and the image.

use koebi_doc::Value;
use koebi_doc::kinds::{fill, float, path_object, transform, vector};

use super::super::Panel;
use super::settings::{setting, tall};
use super::*;
use crate::editors::placement::PARENT_ROW;

const TEAL: Color = Color::from_hex(0x00_80_80);
const RED: Color = Color::from_hex(0xD0_30_20);

/// The id of the source's button under field `field`.
fn source(field: WidgetId) -> WidgetId {
    field.with(40)
}

/// The id of the unlink button under field `field`.
fn unlink(field: WidgetId) -> WidgetId {
    field.with(41)
}

/// A [`tall`] editor of the square, its fill's color driven by the color of a copy's fill, the
/// copy named "Shape 2": the editor, the square's fill, the copy and the row's color field.
fn driven() -> (Harness, NodeId, NodeId, WidgetId) {
    let mut copy = None;
    let (mut harness, square) = tall(|document, square| {
        let paint = ops::paints(document, square).next().unwrap();
        ops::set_color(document, paint, fill::COLOR.index(), TEAL.to_linear()).unwrap();
        let copies = ops::duplicate(document, &[square], Vector::new(30.0, 0.0)).unwrap();
        let shape = copies[0].copy;
        ops::rename(document, shape, "Shape 2").unwrap();
        let theirs = ops::paints(document, shape).next().unwrap();
        ops::set_color(document, theirs, fill::COLOR.index(), RED.to_linear()).unwrap();
        // Their fill's color, passed through.
        let to = SocketRef::new(paint, fill::COLOR.index());
        let out = fill::KIND.pass_through_of(fill::COLOR.index()).unwrap();
        document.link(SocketRef::new(theirs, out), to).unwrap();
        copy = Some(shape);
    });
    harness.open_but(&[Panel::Fills, Panel::Strokes, Panel::Order]);
    harness.frame();
    let paint = harness.paints(square)[0];
    let color = setting(ids::FILL, fill::COLOR.index());
    (harness, paint, copy.unwrap(), color)
}

/// The square of [`document`] in the Object tab, its location driven by a Vector node holding
/// (5, 7) and its opacity by a Float node holding 0.4: the editor and the square.
fn placed() -> (Harness, NodeId) {
    let (mut document, [square, _]) = document(0);
    let location = document.add_node(vector::KIND).unwrap();
    ops::set_property(
        &mut document,
        location,
        0,
        Value::Vector(Vector::new(5.0, 7.0)),
    )
    .unwrap();
    let opacity = document.add_node(float::KIND).unwrap();
    ops::set_property(&mut document, opacity, 0, Value::Float(0.4)).unwrap();
    for (node, input) in [
        (location, path_object::LOCATION.index()),
        (opacity, path_object::OPACITY.index()),
    ] {
        let to = SocketRef::new(square, input);
        document.link(SocketRef::new(node, 0), to).unwrap();
    }
    let mut harness = Harness::sized(document, 480.0);
    harness.frame();
    (harness, square)
}

/// The square of [`document`] in the Object tab, its space a Transform node moving by
/// (50, 50): the editor and the square.
fn in_space() -> (Harness, NodeId) {
    let (mut document, [square, _]) = document(0);
    let space = document.add_node(transform::KIND).unwrap();
    let by = Value::Vector(Vector::new(50.0, 50.0));
    ops::set_property(&mut document, space, transform::LOCATION.index(), by).unwrap();
    let from = SocketRef::new(space, transform::TRANSFORM.index());
    let to = SocketRef::new(square, path_object::PARENT.index());
    document.link(from, to).unwrap();
    let mut harness = Harness::sized(document, 480.0);
    harness.frame();
    (harness, square)
}

#[test]
fn a_driven_row_shows_its_source_below_which_selects_the_object_holding_it() {
    let (mut harness, _, copy, color) = driven();
    let (field, button, square) = (
        harness.rect_of(color),
        harness.rect_of(source(color)),
        harness.rect_of(unlink(color)),
    );
    // A row of its own below the field, across the columns, the square ending with the field.
    let opacity = harness.rect_of(setting(ids::FILL, fill::OPACITY.index()));
    assert!(button.min.y >= field.max.y && button.max.y <= opacity.min.y);
    assert!(button.min.x < field.min.x);
    let gap = harness.styles.property_group.column_gap;
    assert!(
        (square.max.x - field.max.x).abs() < 0.01,
        "{square:?} {field:?}"
    );
    assert!((square.width() - square.height()).abs() < 0.01);
    assert!((square.min.x - button.max.x - gap).abs() < 0.01);
    // A click selects the copy alone, active: a step that changes no document.
    harness.click(source(color));
    harness.frame();
    let selection = harness.session.selection();
    assert_eq!(
        (selection.objects(), selection.active()),
        (&[copy][..], Some(copy))
    );
    assert_eq!(harness.last_step(), Some("Select"));
}

#[test]
fn unlinking_keeps_the_color_shown_in_one_step() {
    let (mut harness, paint, _, color) = driven();
    let steps = harness.steps();
    harness.click(unlink(color));
    harness.frame();
    let to = SocketRef::new(paint, fill::COLOR.index());
    assert_eq!(harness.document().graph().links_into(to), []);
    assert_eq!(
        transforms::input_value(harness.document().graph(), to),
        Some(Value::Color(RED.to_linear()))
    );
    assert_eq!(
        (harness.steps(), harness.last_step()),
        (steps + 1, Some("Unlink"))
    );
    // Its own color now: no source, and the field edits.
    assert!(harness.state.widget_rect(source(color)).is_none());
}

#[test]
fn the_object_tab_shows_where_its_location_and_opacity_come_from() {
    let (mut harness, square) = placed();
    let location = source(field(0));
    let opacity = source(compositing(compositing_ids::OPACITY));
    assert!(harness.state.widget_rect(location).is_some());
    assert!(harness.state.widget_rect(opacity).is_some());
    // The rotation, its own: none.
    assert!(harness.state.widget_rect(source(field(2))).is_none());
    // A node no object holds: nothing to select.
    let steps = harness.steps();
    harness.click(location);
    harness.frame();
    assert_eq!(harness.session.selection().active(), Some(square));
    assert_eq!(harness.steps(), steps);
    // Unlinked, the location keeps the value it showed.
    harness.click(unlink(field(0)));
    harness.frame();
    assert_eq!(harness.local(square).location, Vector::new(5.0, 7.0));
    assert!(!transforms::driven(harness.document().graph(), square).location);
    assert_eq!(harness.last_step(), Some("Unlink"));
    assert!(harness.state.widget_rect(location).is_none());
    // The opacity shows the link's value, and keeps it unlinked once the panels slid up.
    harness.settle();
    let shown = |harness: &Harness| ops::opacity(harness.document(), square).unwrap();
    assert_eq!(shown(&harness).value, 0.4);
    harness.click(unlink(compositing(compositing_ids::OPACITY)));
    harness.frame();
    assert_eq!(
        (shown(&harness).value, shown(&harness).linked),
        (0.4, false)
    );
    assert!(harness.state.widget_rect(opacity).is_none());
}

#[test]
fn the_object_tab_shows_the_space_its_placement_applies_in_above_it() {
    let (mut harness, square) = in_space();
    let parent = field(PARENT_ROW);
    let (row, location) = (harness.rect_of(source(parent)), harness.rect_of(field(0)));
    assert!(row.max.y <= location.min.y, "{row:?} above {location:?}");
    // The fields show the square's own placement, which applies in that space (#515).
    assert_eq!(harness.local(square).location, Vector::new(40.0, 30.0));
    let world = transforms::world(harness.document().graph(), square);
    assert_eq!(world.translation(), Vector::new(90.0, 80.0));
    // Cleared, the square keeps its place in the world, its location now the world's, in one
    // step; and no space to show.
    let steps = harness.steps();
    harness.click(unlink(parent));
    harness.frame();
    assert_eq!(transforms::world(harness.document().graph(), square), world);
    assert_eq!(harness.local(square).location, Vector::new(90.0, 80.0));
    assert_eq!(
        (harness.steps(), harness.last_step()),
        (steps + 1, Some("Clear and Keep Transformation"))
    );
    assert!(harness.state.widget_rect(source(parent)).is_none());
    // An object whose space no link gives shows none.
    let (harness, _) = placed();
    assert!(harness.state.widget_rect(source(parent)).is_none());
}

#[test]
fn a_driven_row_waits_while_a_gesture_runs() {
    let (mut harness, paint, _, color) = driven();
    let selection = harness.session.selection().clone();
    let held = Owner(99);
    harness
        .session
        .begin(held, "Hold")
        .expect("no gesture runs");
    harness.frame();
    let steps = harness.steps();
    harness.click(source(color));
    harness.click(unlink(color));
    harness.session.cancel(held);
    harness.frame();
    assert_eq!(harness.session.selection(), &selection);
    assert_eq!(harness.steps(), steps);
    let to = SocketRef::new(paint, fill::COLOR.index());
    assert!(transforms::is_driven(harness.document().graph(), to));
}

#[test]
fn steady_frames_of_driven_rows_allocate_nothing() {
    let (mut harness, _, _, _) = driven();
    harness.frame();
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(
        count, 0,
        "a steady frame of a driven paint row allocates nothing"
    );
    let (mut harness, _) = placed();
    harness.frame();
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(
        count, 0,
        "a steady frame of driven placement rows allocates nothing"
    );
    let (mut harness, _) = in_space();
    harness.frame();
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(
        count, 0,
        "a steady frame of a space's row allocates nothing"
    );
}

#[test]
fn driven_rows_cut_no_label_in_any_language() {
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            let (mut harness, ..) = driven();
            harness.frame();
            let cut: Vec<_> = harness.state.truncated_labels().collect();
            assert!(cut.is_empty(), "{}: {cut:?}", language.code());
            for made in [placed, in_space] {
                let (mut harness, _) = made();
                harness.frame();
                let cut: Vec<_> = harness.state.truncated_labels().collect();
                assert!(cut.is_empty(), "{}: {cut:?}", language.code());
            }
        });
    }
}

#[test]
fn a_driven_row_golden() {
    // The square's location following the group's, the group named "Frame".
    let (mut document, [square, group]) = document(0);
    ops::rename(&mut document, group, "Frame").unwrap();
    let location = koebi_doc::kinds::group_object::KIND.outputs.len();
    let to = SocketRef::new(square, path_object::LOCATION.index());
    document.link(SocketRef::new(group, location), to).unwrap();
    let mut harness = Harness::sized(document, 240.0);
    harness.view.fold(Panel::Compositing);
    for _ in 0..3 {
        harness.frame();
    }
    assert!(harness.state.widget_rect(source(field(0))).is_some());
    assert_golden(&mut harness, "properties_link");
}

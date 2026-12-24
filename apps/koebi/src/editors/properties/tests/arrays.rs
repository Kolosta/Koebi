//! The Modifiers tab's arrays: the fields each layout shows, grips that move a modifier among
//! those of its sort only, and the panel's image.

use koebi_doc::kinds::{array, offset, transform_geometry};
use koebi_doc::{EnumKind, Value};

use super::super::modifiers::part;
use super::modifiers::{drag_grip, input, modified, of, panel};
use super::*;

/// The inputs of Array `copies` whose fields show, in their order.
fn shown(harness: &Harness, copies: NodeId) -> Vec<usize> {
    (1..array::KIND.inputs.len())
        .filter(|&index| {
            // A number, a menu, a box; the axes of a vector; the parts of a transform.
            let field = input(copies, index);
            [field, field.with(0), field.with(0).with(0)]
                .into_iter()
                .any(|id| harness.state.widget_rect(id).is_some())
        })
        .collect()
}

/// The value of input `index` of `node`.
fn value(harness: &Harness, node: NodeId, index: usize) -> Option<Value> {
    (harness.document().graph().node(node)).and_then(|node| node.input(index).cloned())
}

/// Sets inputs of Array `copies` to the choices given, in one step.
fn lay_out(harness: &mut Harness, copies: NodeId, choices: &[(usize, EnumKind, u32)]) {
    harness
        .session
        .run("Lay out", |document| {
            choices.iter().try_for_each(|&(index, kind, variant)| {
                ops::set_property(document, copies, index, Value::Enum(kind, variant))
            })
        })
        .expect("laid out");
    harness.frame();
    harness.frame();
}

#[test]
fn an_array_shows_the_fields_of_its_layout_each_change_one_step() {
    let (mut harness, _, _, added) = modified(&[array::KIND], 900.0);
    let copies = added[0];
    let (mode, count, line, spread) = (
        array::MODE.index(),
        array::COUNT.index(),
        array::LINE.index(),
        array::SPREAD.index(),
    );
    // On a line, by default at shares of the object's size.
    let (spin, growth) = (array::SPIN.index(), array::GROWTH.index());
    let on_a_line = |reads| [mode, count, line, reads, spin, growth];
    assert_eq!(shown(&harness, copies), on_a_line(array::FACTORS.index()));
    let steps = harness.steps();
    harness.choose(input(copies, line), 2);
    assert_eq!(shown(&harness, copies), on_a_line(array::END.index()));
    assert_eq!(harness.last_step(), Some("Spacing"));
    // Round a circle, over all of it, an arc, or by an angle.
    harness.choose(input(copies, mode), 2);
    let (radius, align) = (array::RADIUS.index(), array::ALIGN.index());
    assert_eq!(
        shown(&harness, copies),
        [mode, count, radius, spread, align]
    );
    harness.choose(input(copies, spread), 1);
    let sweep = array::SWEEP.index();
    assert_eq!(
        shown(&harness, copies),
        [mode, count, radius, spread, sweep, align]
    );
    harness.choose(input(copies, spread), 2);
    let angle = array::ANGLE.index();
    assert_eq!(
        shown(&harness, copies),
        [mode, count, radius, spread, angle, align]
    );
    // By a step: its transform alone.
    harness.choose(input(copies, mode), 0);
    assert_eq!(shown(&harness, copies), [mode, count, array::STEP.index()]);
    assert_eq!(
        value(&harness, copies, mode),
        Some(Value::Enum(EnumKind::ArrayMode, 0))
    );
    // As many copies as typed, the original among them: one at least.
    harness.type_in(input(copies, count), "5");
    assert_eq!(value(&harness, copies, count), Some(Value::Int(5)));
    harness.type_in(input(copies, count), "0");
    assert_eq!(value(&harness, copies, count), Some(Value::Int(1)));
    assert_eq!(harness.steps(), steps + 7);
    assert_eq!(harness.last_step(), Some("Count"));
}

#[test]
fn a_grip_moves_its_modifier_among_those_of_its_sort_only() {
    let kinds = [
        transform_geometry::KIND,
        offset::KIND,
        array::KIND,
        array::KIND,
    ];
    let (mut harness, square, _, added) = modified(&kinds, 1400.0);
    let [moved, grown, first, second] = added[..] else {
        unreachable!()
    };
    assert_eq!(harness.modifiers(square), [moved, grown, first, second]);
    // Dragged past the arrays, a shaping modifier lands after the others only.
    let steps = harness.steps();
    let grip = harness.rect_of(of(moved, part::GRIP)).center();
    let below = harness.rect_of(panel(second)).max.y + 300.0;
    drag_grip(&mut harness, grip, below);
    assert_eq!(harness.modifiers(square), [grown, moved, first, second]);
    assert_eq!(harness.last_step(), Some("Move Modifier"));
    // Dragged above every one, an array lands before the other arrays only.
    let grip = harness.rect_of(of(second, part::GRIP)).center();
    drag_grip(&mut harness, grip, -300.0);
    assert_eq!(harness.modifiers(square), [grown, moved, second, first]);
    assert_eq!(harness.steps(), steps + 2);
}

#[test]
fn a_modifier_alone_of_its_sort_keeps_its_place() {
    // Its grip takes no pointer; those of two arrays do.
    let kinds = [offset::KIND, array::KIND, array::KIND];
    let (mut harness, square, _, added) = modified(&kinds, 1200.0);
    let [grown, first, second] = added[..] else {
        unreachable!()
    };
    let grips = |harness: &Harness| {
        [grown, first, second].map(|modifier| {
            (harness.state)
                .widget_rect(of(modifier, part::GRIP))
                .is_some()
        })
    };
    assert_eq!(grips(&harness), [false, true, true]);
    harness
        .session
        .run("Remove", |document| {
            ops::remove_modifier(document, square, first)
        })
        .expect("removed");
    harness.frame();
    assert_eq!(grips(&harness), [false, false, false]);
}

#[test]
fn a_steady_frame_of_arrays_allocates_nothing() {
    let kinds = [offset::KIND, array::KIND, array::KIND];
    let (mut harness, _, _, added) = modified(&kinds, 1200.0);
    lay_out(
        &mut harness,
        added[2],
        &[
            (array::MODE.index(), EnumKind::ArrayMode, 2),
            (array::SPREAD.index(), EnumKind::ArraySpread, 1),
        ],
    );
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(count, 0, "a steady frame of arrays allocated");
    // An array's grip held still, kept among the arrays.
    let grip = harness.rect_of(of(added[2], part::GRIP)).center();
    harness.input.pointer_moved(grip);
    harness.frame();
    harness.input.primary_button(true, grip);
    harness.frame();
    harness.input.pointer_moved(grip - Vec2::new(0.0, 600.0));
    harness.frame();
    harness.frame();
    harness.settle();
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(count, 0, "a frame with an array's grip held allocated");
    harness
        .input
        .primary_button(false, grip - Vec2::new(0.0, 600.0));
    harness.frame();
}

#[test]
fn an_array_cuts_no_label_in_any_language() {
    // Every layout, each way its line spaces and its circle spreads its copies.
    let layouts: [&[(usize, EnumKind, u32)]; 6] = [
        &[(array::LINE.index(), EnumKind::ArrayLine, 0)],
        &[(array::LINE.index(), EnumKind::ArrayLine, 1)],
        &[(array::LINE.index(), EnumKind::ArrayLine, 2)],
        &[
            (array::MODE.index(), EnumKind::ArrayMode, 2),
            (array::SPREAD.index(), EnumKind::ArraySpread, 1),
        ],
        &[
            (array::MODE.index(), EnumKind::ArrayMode, 2),
            (array::SPREAD.index(), EnumKind::ArraySpread, 2),
        ],
        &[(array::MODE.index(), EnumKind::ArrayMode, 0)],
    ];
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            let (mut harness, _, _, added) = modified(&[array::KIND], 900.0);
            for layout in layouts {
                lay_out(&mut harness, added[0], layout);
                let cut: Vec<_> = harness.state.truncated_labels().collect();
                assert!(cut.is_empty(), "{}: {layout:?}: {cut:?}", language.code());
            }
        });
    }
}

#[test]
fn the_array_panel_golden() {
    // Copies round the whole of a circle.
    let (mut harness, _, _, added) = modified(&[array::KIND], 240.0);
    let circle = (array::MODE.index(), EnumKind::ArrayMode, 2);
    lay_out(&mut harness, added[0], &[circle]);
    harness.input.pointer_moved(Vec2::new(-10.0, -10.0));
    harness.settle();
    assert_golden(&mut harness, "properties_array");
}

//! The Modifiers tab's Along Paths: the fields each distribution and side shows, the content
//! row, and the panel's image.

use koebi_doc::kinds::along_path;
use koebi_doc::{AlongDistribution, AlongSide, SocketValue, Value};

use super::modifiers::{input, modified, picked};
use super::*;

/// The inputs of Along Path `copies` whose fields show, by index.
fn shown(harness: &Harness, copies: NodeId) -> Vec<usize> {
    (0..along_path::KIND.inputs.len())
        .filter(|&index| {
            // A number, a menu, a box.
            let field = input(copies, index);
            [field, field.with(0)]
                .into_iter()
                .any(|id| harness.state.widget_rect(id).is_some())
        })
        .collect()
}

/// The value of input `index` of `node`.
fn value(harness: &Harness, node: NodeId, index: usize) -> Option<Value> {
    (harness.document().graph().node(node)).and_then(|node| node.input(index).cloned())
}

/// Sets inputs of Along Path `copies` as `values` say, its content to `content`, in one step.
fn set_up(
    harness: &mut Harness,
    copies: NodeId,
    content: Option<NodeId>,
    values: &[(usize, Value)],
) {
    harness
        .session
        .run("Set up", |document| {
            ops::set_copied(document, copies, content)?;
            (values.iter()).try_for_each(|(index, value)| {
                ops::set_property(document, copies, *index, value.clone())
            })
        })
        .expect("set up");
    harness.frame();
    harness.frame();
}

#[test]
fn an_along_path_shows_the_fields_of_its_distribution_and_side_each_change_one_step() {
    let (mut harness, _, _, added) = modified(&[along_path::KIND], 1400.0);
    let copies = added[0];
    let (distribution, side) = (along_path::DISTRIBUTION.index(), along_path::SIDE.index());
    // The fields shown, by index: the spread, each copy, its groups and trims, how it composites.
    let rest = |spread: &[usize], offset: &[usize]| {
        let mut fields = vec![distribution];
        fields.extend(spread);
        fields.extend([
            along_path::ALIGN.index(),
            along_path::ROTATION.index(),
            along_path::SCALE.index(),
            side,
        ]);
        fields.extend(offset);
        fields.extend([
            along_path::GROUP_COUNT.index(),
            along_path::GROUP_PITCH.index(),
        ]);
        // The phase moves groups a distribution spreads; on each point, none.
        if !spread.is_empty() {
            fields.push(along_path::PHASE.index());
        }
        fields.extend([
            along_path::START_TRIM.index(),
            along_path::END_TRIM.index(),
            along_path::BLEND.index(),
            along_path::OPACITY.index(),
        ]);
        fields
    };
    // By default a count of copies, on the path.
    let count = along_path::COUNT.index();
    assert_eq!(shown(&harness, copies), rest(&[count], &[]));
    let steps = harness.steps();
    let spreads = [
        (1, along_path::SPACING.index()),
        (2, along_path::GAP.index()),
        (3, along_path::DENSITY.index()),
    ];
    for (choice, reads) in spreads {
        harness.choose(input(copies, distribution), choice);
        assert_eq!(shown(&harness, copies), rest(&[reads], &[]));
    }
    assert_eq!(harness.last_step(), Some("Distribution"));
    // On each point, nothing more says where.
    harness.choose(input(copies, distribution), 4);
    assert_eq!(shown(&harness, copies), rest(&[], &[]));
    assert_eq!(
        value(&harness, copies, distribution),
        Some(AlongDistribution::Points.into_value())
    );
    // Beside the path, how far.
    harness.choose(input(copies, side), 1);
    let offset = along_path::OFFSET.index();
    assert_eq!(shown(&harness, copies), rest(&[], &[offset]));
    assert_eq!(
        value(&harness, copies, side),
        Some(AlongSide::Left.into_value())
    );
    // As many copies as typed: one at least.
    harness.choose(input(copies, distribution), 0);
    harness.type_in(input(copies, count), "7");
    assert_eq!(value(&harness, copies, count), Some(Value::Int(7)));
    harness.type_in(input(copies, count), "0");
    assert_eq!(value(&harness, copies, count), Some(Value::Int(1)));
    assert_eq!(harness.steps(), steps + 8);
    assert_eq!(harness.last_step(), Some("Count"));
}

#[test]
fn the_content_row_takes_the_selected_path_object_selects_it_and_clears_it() {
    let (mut harness, square, circle, added) = modified(&[along_path::KIND], 600.0);
    let copies = added[0];
    // Nothing else selected: nothing to take, nothing to clear or select.
    let steps = harness.steps();
    harness.click(picked(copies, 1));
    harness.click(picked(copies, 2));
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
    let steps = harness.steps();
    harness.click(picked(copies, 1));
    assert_eq!(ops::copied_by(harness.document(), copies), Some(circle));
    assert_eq!(harness.last_step(), Some("Set Content"));
    harness.click(picked(copies, 2));
    assert_eq!(ops::copied_by(harness.document(), copies), None);
    assert_eq!(harness.steps(), steps + 2);
    // Its name selects it alone.
    harness.click(picked(copies, 1));
    harness.click(picked(copies, 0));
    assert_eq!(harness.session.selection().objects(), [circle]);
    assert_eq!(harness.session.selection().active(), Some(circle));
}

#[test]
fn a_steady_frame_of_an_along_path_allocates_nothing() {
    let (mut harness, _, circle, added) = modified(&[along_path::KIND], 1400.0);
    let side = (along_path::SIDE.index(), AlongSide::Right.into_value());
    set_up(&mut harness, added[0], Some(circle), &[side]);
    harness.settle();
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(count, 0, "a steady frame of an along path allocated");
}

#[test]
fn an_along_path_cuts_no_label_in_any_language() {
    // Each distribution, beside the path; copying the circle, then nothing.
    let distributions = [
        AlongDistribution::Count,
        AlongDistribution::Spacing,
        AlongDistribution::Gap,
        AlongDistribution::Density,
        AlongDistribution::Points,
    ];
    let side = (along_path::SIDE.index(), AlongSide::Left.into_value());
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            let (mut harness, _, circle, added) = modified(&[along_path::KIND], 1400.0);
            for (at, distribution) in distributions.into_iter().enumerate() {
                let spread = (along_path::DISTRIBUTION.index(), distribution.into_value());
                let content = (at % 2 == 0).then_some(circle);
                set_up(&mut harness, added[0], content, &[spread, side.clone()]);
                let cut: Vec<_> = harness.state.truncated_labels().collect();
                assert!(
                    cut.is_empty(),
                    "{}: {distribution:?}: {cut:?}",
                    language.code()
                );
            }
        });
    }
}

#[test]
fn the_along_path_panel_golden() {
    // Copying the circle on each point of the square: its spread, then how each copy lies.
    let (mut harness, _, circle, added) = modified(&[along_path::KIND], 232.0);
    let points = AlongDistribution::Points.into_value();
    let spread = (along_path::DISTRIBUTION.index(), points);
    set_up(&mut harness, added[0], Some(circle), &[spread]);
    harness.input.pointer_moved(Vec2::new(-10.0, -10.0));
    harness.settle();
    assert_golden(&mut harness, "properties_along_path");
}

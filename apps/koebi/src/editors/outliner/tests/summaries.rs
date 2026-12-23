//! What a folded row of the Outliner shows of what it holds ([`super::super::summary`]): the
//! rows right under it counted by kind in a fixed order, an object's marks with it, what the
//! filter leaves out aside, the kinds holding a selected row marked as the selection changes.

use koebi_icons::{actions, curves, modes, objects, tools};
use koebi_ui::{RowSummary, SummaryPart};

use super::super::filter::{Filter, Kinds};
use super::super::{Style, icon_of};
use super::parts::holders;
use super::*;

impl Harness {
    /// What the row showing `target` shows folded.
    fn summary(&self, target: Target) -> Vec<SummaryPart> {
        let style = Style::resolve(&self.design);
        let mut summary = RowSummary::default();
        self.view.summaries.summarize(
            &self.view.rows,
            self.key(target),
            |kind| icon_of(kind, &style).0,
            &mut summary,
        );
        summary.parts().collect()
    }
}

/// A kind of a summary, none of its rows selected.
fn part(icon: koebi_icons::IconId, count: usize) -> SummaryPart {
    SummaryPart {
        icon,
        count,
        selected: false,
    }
}

/// The same kind, one of its rows selected.
fn selected(icon: koebi_icons::IconId, count: usize) -> SummaryPart {
    SummaryPart {
        selected: true,
        ..part(icon, count)
    }
}

#[test]
fn a_folded_row_counts_what_lies_right_under_it_by_kind_an_object_its_marks_too() {
    let holders = holders();
    let (square, dot, echo) = (holders.square, holders.dot, holders.echo);
    let harness = Harness::new(holders.document);
    // Its child, its fill, its stroke and the stroke's two marks; not the child's own fill.
    assert_eq!(
        harness.summary(Target::Object(square)),
        [
            part(curves::BEZIER, 1),
            part(tools::COLORIZE, 1),
            part(tools::DRAW, 1),
            part(modes::LINE_MARK, 2),
        ]
    );
    assert_eq!(
        harness.summary(Target::Object(dot)),
        [part(tools::COLORIZE, 1)]
    );
    assert_eq!(
        harness.summary(Target::Object(echo)),
        [part(actions::THREE_BALLS, 1)]
    );
    // Shapes come before instances, pages last, whatever order the rows come in.
    assert_eq!(
        harness.summary(Target::Project),
        [
            part(curves::BEZIER, 1),
            part(actions::NEW_INSTANCE, 1),
            part(objects::FRAME_FILLED, 1),
        ]
    );
}

#[test]
fn what_the_filter_leaves_out_is_not_counted() {
    let holders = holders();
    let mut harness = Harness::new(holders.document);
    harness.view.filter = Filter {
        kinds: Kinds::ALL.with(Kinds::PAGES, false),
        ..Filter::default()
    };
    harness.frame();
    assert_eq!(
        harness.summary(Target::Project),
        [part(curves::BEZIER, 1), part(actions::NEW_INSTANCE, 1)]
    );
}

#[test]
fn what_a_left_out_row_holds_counts_with_what_holds_it() {
    let sample = sample();
    let mut harness = Harness::new(sample.document);
    let shapes = |harness: &Harness| {
        harness
            .summary(Target::Project)
            .into_iter()
            .filter(|part| [curves::BEZIER, objects::SHAPE_CATEGORY].contains(&part.icon))
            .collect::<Vec<_>>()
    };
    // The Clouds, Sun and Moon lie in no collection.
    assert_eq!(
        shapes(&harness),
        [part(objects::SHAPE_CATEGORY, 1), part(curves::BEZIER, 2)]
    );
    // Without groups, the Clouds' members take its place.
    harness.view.filter = Filter {
        kinds: Kinds::ALL.with(Kinds::GROUPS, false),
        ..Filter::default()
    };
    harness.frame();
    assert_eq!(shapes(&harness), [part(curves::BEZIER, 4)]);
}

#[test]
fn the_kinds_holding_a_selected_row_follow_the_selection() {
    let holders = holders();
    let (square, dot) = (holders.square, holders.dot);
    let [circle, _] = holders.marks();
    let mut harness = Harness::new(holders.document);
    harness.select_elsewhere(&[dot]);
    harness.frame();
    assert_eq!(
        harness.summary(Target::Object(square)),
        [
            selected(curves::BEZIER, 1),
            part(tools::COLORIZE, 1),
            part(tools::DRAW, 1),
            part(modes::LINE_MARK, 2),
        ]
    );
    // A mark selected on its object: the marks show it, the child no longer does.
    let mut selection = harness.document().selection().clone();
    selection.clear();
    selection.select(square);
    selection.select_mark(circle);
    harness.session.select(Owner(1), selection).unwrap();
    harness.frame();
    assert_eq!(
        harness.summary(Target::Object(square)),
        [
            part(curves::BEZIER, 1),
            part(tools::COLORIZE, 1),
            part(tools::DRAW, 1),
            selected(modes::LINE_MARK, 2),
        ]
    );
    // The project's shapes hold the selected object.
    assert_eq!(
        harness.summary(Target::Project)[0],
        selected(curves::BEZIER, 1)
    );
}

#[test]
fn a_folded_row_draws_its_summary_after_its_label() {
    let holders = holders();
    let (square, dot) = (holders.square, holders.dot);
    let mut harness = Harness::new(holders.document);
    harness.select_elsewhere(&[dot]);
    harness.frame();
    let y = harness.row(Target::Object(square), 0).y;
    let on_row = |harness: &Harness| {
        harness
            .scene
            .icon_draws()
            .filter(|&([_, top, _, height], _)| (top..top + height).contains(&y))
            .count()
    };
    let folded = on_row(&harness);
    harness.unfold(Target::Object(square));
    // Its icon and its eye stay; its four kinds go.
    assert_eq!(on_row(&harness), folded - 4);
}

#[test]
fn steady_frames_showing_summaries_allocate_nothing() {
    let holders = holders();
    let (square, dot) = (holders.square, holders.dot);
    let mut harness = Harness::new(holders.document);
    harness.select_elsewhere(&[dot]);
    harness
        .input
        .pointer_moved(harness.row(Target::Object(square), 0));
    for _ in 0..3 {
        harness.frame();
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(
        count, 0,
        "a steady frame showing summaries allocates nothing"
    );
    // Counted again as the selection changes, into the same buffers.
    harness.select_elsewhere(&[square]);
    harness.frame();
    harness.select_elsewhere(&[dot]);
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert!(
        count <= 1,
        "the summaries reuse their buffers ({count} allocations)"
    );
}

#[test]
fn what_objects_hold_in_the_outliner_golden() {
    let Some(gpu) = koebi_testkit::gpu_or_skip("what_objects_hold_in_the_outliner_golden") else {
        return;
    };
    let mut offscreen = window::Offscreen::new(&gpu);
    let mut holders = holders();
    let (square, dot, echo) = (holders.square, holders.dot, holders.echo);
    let [circle, _] = holders.marks();
    // Pin, under Dot, which stays folded.
    let doc = &mut holders.document;
    let pin = ops::add_shape(doc, holders.stack, Shape::Rectangle(Vector::new(4.0, 4.0))).unwrap();
    ops::rename(doc, pin, "Pin").unwrap();
    ops::parent(doc, pin, dot).unwrap();
    let mut harness = Harness::sized(holders.document, 240.0);
    // Echo's linked data; Square's stroke with its marks, its fill and Dot, folded: Pin
    // selected shows on its kind. Square active with its circle mark.
    harness.unfold(Target::Object(echo));
    harness.unfold(Target::Object(square));
    let mut selection = harness.document().selection().clone();
    selection.clear();
    for object in [pin, square] {
        selection.select(object);
    }
    selection.select_mark(circle);
    harness.session.select(Owner(1), selection).unwrap();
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
        "outliner_parts",
        &image,
        koebi_testkit::Tolerance::new(3, 8),
    );
    gpu.assert_no_validation_errors();
}

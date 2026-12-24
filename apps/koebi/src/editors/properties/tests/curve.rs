//! The Curve panel: shown for a path object of its own points only, acting on every subpath in
//! Object mode and on those of the selected points in Edit mode, in one undo step each, the
//! selection following the points; its steady frames, its labels and its image.

use koebi_doc::Mode;
use koebi_doc::session::{Element, Part};
use koebi_geom::{Anchor, NurbsKnots, Path, Point, Spline, SplineKind, Subpath};

use super::*;

/// The id of the Curve panel's part `part`.
fn curve(part: u64) -> WidgetId {
    ID.with(ids::CURVE).with(part)
}

/// An open line of `count` corners along x, 10 apart, at height `y`, of `spline`.
fn line(count: usize, y: f64, spline: Spline) -> Subpath {
    Subpath {
        anchors: (0..count)
            .map(|i| Anchor::corner(Point::new(i as f64 * 10.0, y)))
            .collect(),
        closed: false,
        spline,
    }
}

/// A document of a path object of a Bézier line of three points and a NURBS line of four,
/// selected and active; the object.
fn lines() -> (Document, NodeId) {
    let (mut document, page) = ops::new_document().unwrap();
    let path = Path {
        subpaths: vec![line(3, 0.0, Spline::Bezier), line(4, 20.0, Spline::NURBS)],
    };
    let object = ops::add_shape(&mut document, page.stack, Shape::Path(path)).unwrap();
    let mut selection = Selection::default();
    selection.select(object);
    document.select(selection, "Select");
    (document, object)
}

/// `object`'s path in `harness`'s document.
fn path_of(harness: &Harness, object: NodeId) -> Path {
    (**ops::path_of(harness.document(), object).expect("a path")).clone()
}

/// Puts `harness` in Edit mode, the point `anchor` of subpath `subpath` of `object` selected
/// and active.
fn edit_point(harness: &mut Harness, object: NodeId, subpath: u32, anchor: u32) {
    harness
        .session
        .set_mode(Mode::Edit)
        .expect("no gesture runs");
    let mut selection = harness.document().selection().clone();
    selection.clear_elements();
    selection.toggle_element(Element {
        object,
        subpath,
        anchor,
        part: Part::Point,
    });
    harness
        .session
        .select(Owner(99), selection)
        .expect("no gesture runs");
    // The panel grows its NURBS rows: the first frame measures them, the second shows them.
    harness.frame();
    harness.frame();
}

#[test]
fn the_curve_panel_shows_for_a_path_of_its_own_points_only() {
    let (document, _) = document(0);
    let harness = Harness::new(document);
    assert!(
        harness
            .state
            .widget_rect(curve(curve_ids::SPLINE))
            .is_none()
    );
    let (document, _) = lines();
    let harness = Harness::new(document);
    assert!(
        harness
            .state
            .widget_rect(curve(curve_ids::SPLINE))
            .is_some()
    );
    // The first subpath shows: a Bézier one has no order.
    assert!(harness.state.widget_rect(curve(curve_ids::ORDER)).is_none());
}

#[test]
fn in_object_mode_it_changes_every_subpath_in_one_step_each() {
    let (document, object) = lines();
    let mut harness = Harness::new(document);
    let steps = harness.steps();
    harness.choose(curve(curve_ids::SPLINE), 1);
    let kinds: Vec<SplineKind> = (path_of(&harness, object).subpaths.iter())
        .map(|subpath| subpath.spline.kind())
        .collect();
    assert_eq!(kinds, [SplineKind::Poly, SplineKind::Poly]);
    assert_eq!(harness.last_step(), Some("Spline"));
    harness.click(curve(curve_ids::CYCLIC));
    let closed: Vec<bool> = (path_of(&harness, object).subpaths.iter())
        .map(|subpath| subpath.closed)
        .collect();
    assert_eq!(closed, [true, true]);
    assert_eq!(harness.last_step(), Some("Cyclic"));
    assert_eq!(harness.steps(), steps + 2);
}

#[test]
fn a_toggle_the_subpaths_disagree_on_sets_them_all() {
    let (document, object) = lines();
    let mut harness = Harness::new(document);
    // The NURBS line closed, the Bézier one open: Cyclic shows mixed; a click closes both.
    edit_point(&mut harness, object, 1, 0);
    harness.click(curve(curve_ids::CYCLIC));
    assert!(path_of(&harness, object).subpaths[1].closed);
    harness
        .session
        .set_mode(Mode::Object)
        .expect("no gesture runs");
    harness.frame();
    let steps = harness.steps();
    harness.click(curve(curve_ids::CYCLIC));
    let closed: Vec<bool> = (path_of(&harness, object).subpaths.iter())
        .map(|subpath| subpath.closed)
        .collect();
    assert_eq!(closed, [true, true]);
    assert_eq!(harness.steps(), steps + 1);
}

#[test]
fn in_edit_mode_it_acts_on_the_subpaths_of_the_selected_points() {
    let (document, object) = lines();
    let mut harness = Harness::new(document);
    edit_point(&mut harness, object, 1, 2);
    let steps = harness.steps();
    // The active point's NURBS subpath shows: its order and the point's weight.
    harness.type_in(curve(curve_ids::ORDER), "3");
    harness.type_in(curve(curve_ids::WEIGHT), "2.5");
    harness.click(curve(curve_ids::ENDPOINT));
    harness.click(curve(curve_ids::BEZIER));
    let path = path_of(&harness, object);
    assert_eq!(path.subpaths[0].spline, Spline::Bezier);
    assert_eq!(
        path.subpaths[1].spline,
        Spline::Nurbs {
            order: 3,
            knots: NurbsKnots {
                endpoint: false,
                bezier: true,
            },
        }
    );
    let weights: Vec<f64> = path.subpaths[1].anchors.iter().map(|a| a.weight).collect();
    assert_eq!(weights, [1.0, 1.0, 2.5, 1.0]);
    let labels: Vec<_> = harness.document().undo_labels().skip(steps).collect();
    assert_eq!(labels, ["Order", "Weight", "Endpoint", "Bézier"]);
    // No point selected: nothing to act on, the rows dim.
    let mut selection = harness.document().selection().clone();
    selection.clear_elements();
    harness
        .session
        .select(Owner(99), selection)
        .expect("no gesture runs");
    harness.frame();
    let steps = harness.steps();
    harness.click(curve(curve_ids::CYCLIC));
    assert_eq!(harness.steps(), steps);
}

#[test]
fn the_selected_points_follow_a_change_of_spline() {
    let (document, object) = lines();
    let mut harness = Harness::new(document);
    edit_point(&mut harness, object, 0, 2);
    let before = path_of(&harness, object).subpaths[0].anchors[2].position;
    // Bézier to NURBS: the handles' tips become control points too; the point stays selected.
    harness.choose(curve(curve_ids::SPLINE), 2);
    let path = path_of(&harness, object);
    assert_eq!(path.subpaths[0].spline.kind(), SplineKind::Nurbs);
    let elements = harness.document().selection().elements_of(object);
    assert_eq!(elements.len(), 1);
    let element = elements[0];
    let after = path.subpaths[element.subpath as usize].anchors[element.anchor as usize];
    assert_eq!(after.position, before);
}

#[test]
fn a_steady_frame_of_the_curve_panel_allocates_nothing() {
    let (document, object) = lines();
    let mut harness = Harness::new(document);
    edit_point(&mut harness, object, 1, 1);
    for _ in 0..3 {
        harness.frame();
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(
        count, 0,
        "a steady frame of the Curve panel allocates nothing"
    );
}

#[test]
fn the_curve_panel_cuts_no_label_in_any_language() {
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            let (document, object) = lines();
            let mut harness = Harness::new(document);
            edit_point(&mut harness, object, 1, 1);
            harness.frame();
            let cut: Vec<_> = harness.state.truncated_labels().collect();
            assert!(cut.is_empty(), "{}: {cut:?}", language.code());
        });
    }
}

#[test]
fn the_curve_panel_golden() {
    // A NURBS subpath's point edited, the Transform panel folded.
    let (document, object) = lines();
    let mut harness = Harness::sized(document, 240.0);
    harness.view.transform = koebi_ui::CollapsiblePanelState::new(false);
    edit_point(&mut harness, object, 1, 1);
    for _ in 0..3 {
        harness.frame();
    }
    assert!(
        harness
            .state
            .widget_rect(curve(curve_ids::BEZIER))
            .is_some()
    );
    assert_golden(&harness, "properties_curve");
}

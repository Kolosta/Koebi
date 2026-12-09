use koebi_geom::{Anchor, Point, Spline, Subpath, Vector};

use super::*;
use crate::operations::{find, run};

/// An open line of corners along x, 10 apart from x = 0, at `y`.
fn line(count: usize, y: f64) -> Subpath {
    Subpath {
        anchors: (0..count)
            .map(|i| Anchor::corner(Point::new(i as f64 * 10.0, y)))
            .collect(),
        closed: false,
        spline: Spline::Bezier,
    }
}

/// A session in Edit mode over a path object of a line of five points and one of two; the path
/// selected, Edit mode the one step to undo.
fn session() -> (Session, NodeId) {
    let (mut document, page) = ops::new_document().unwrap();
    let path = Path {
        subpaths: vec![line(5, 0.0), line(2, 20.0)],
    };
    let object = ops::add_shape(&mut document, page.stack, Shape::Path(path)).unwrap();
    ops::set_location(&mut document, object, Vector::new(100.0, 0.0)).unwrap();
    let mut selection = Selection::default();
    selection.select(object);
    document.select(selection, "Select");
    document.reset_history();
    let mut session = Session::new(document);
    session.set_mode(Mode::Edit).unwrap();
    (session, object)
}

fn at(object: NodeId, subpath: u32, anchor: u32, part: Part) -> Element {
    Element {
        object,
        subpath,
        anchor,
        part,
    }
}

/// Selects `elements`, the last active.
fn select(session: &mut Session, elements: &[Element]) {
    let mut selection = session.selection().clone();
    selection.clear_elements();
    for &element in elements {
        selection.toggle_element(element);
    }
    session.select(APPLICATION, selection).unwrap();
}

/// The selected points and handles, by subpath, anchor and part.
fn selected(session: &Session, object: NodeId) -> Vec<(u32, u32, Part)> {
    let elements = session.selection().elements_of(object);
    elements
        .iter()
        .map(|element| (element.subpath, element.anchor, element.part))
        .collect()
}

fn path(session: &Session, object: NodeId) -> Path {
    (**ops::path_of(session.document(), object).unwrap()).clone()
}

#[test]
fn all_none_and_invert_take_the_points_shown() {
    let (mut session, object) = session();
    assert!(!find(DESELECT_ALL.id).unwrap().poll(&session));
    assert_eq!(run(SELECT_ALL.id, &mut session), Some(Outcome::Done(None)));
    assert_eq!(selected(&session, object).len(), 7);
    assert!(!find(SELECT_ALL.id).unwrap().poll(&session));
    run(DESELECT_ALL.id, &mut session);
    assert_eq!(selected(&session, object), []);
    // A handle alone counts as its point: inverted, its point goes, the others come.
    select(&mut session, &[at(object, 0, 0, Part::Out)]);
    run(SELECT_INVERT.id, &mut session);
    let inverted = selected(&session, object);
    assert_eq!(inverted.len(), 6);
    assert!(
        inverted
            .iter()
            .all(|&(s, a, part)| part == Part::Point && (s, a) != (0, 0))
    );
    // Steps of the history, which change nothing.
    assert!(!session.document().is_changed());
    assert_eq!(session.document().undo_labels().last(), Some("Select"));
}

#[test]
fn more_less_and_linked_follow_the_subpaths_keeping_the_parts_selected() {
    let (mut session, object) = session();
    select(&mut session, &[at(object, 0, 2, Part::In)]);
    run(SELECT_MORE.id, &mut session);
    let grown = [
        (0, 1, Part::Point),
        (0, 2, Part::Point),
        (0, 2, Part::In),
        (0, 3, Part::Point),
    ];
    assert_eq!(selected(&session, object), grown);
    assert_eq!(
        session.selection().active_element(),
        Some(at(object, 0, 2, Part::In))
    );
    run(SELECT_LESS.id, &mut session);
    let inner = [(0, 2, Part::Point), (0, 2, Part::In)];
    assert_eq!(selected(&session, object), inner);
    run(SELECT_LINKED.id, &mut session);
    assert_eq!(selected(&session, object).len(), 5 + 1);
    assert!(selected(&session, object).iter().all(|&(s, _, _)| s == 0));
}

#[test]
fn hidden_points_are_deselected_left_alone_and_revealed_selected() {
    let (mut session, object) = session();
    assert!(!find(REVEAL.id).unwrap().poll(&session));
    assert!(!find(HIDE.id).unwrap().poll(&session));
    select(&mut session, &[at(object, 0, 1, Part::Point)]);
    assert_eq!(run(HIDE.id, &mut session), Some(Outcome::Done(None)));
    assert!(path(&session, object).subpaths[0].anchors[1].hidden);
    assert_eq!(selected(&session, object), []);
    assert_eq!(session.document().undo_labels().last(), Some("Hide"));
    // Hidden, a point is neither selected nor a neighbour.
    run(SELECT_ALL.id, &mut session);
    assert_eq!(selected(&session, object).len(), 6);
    select(&mut session, &[at(object, 0, 0, Part::Point)]);
    run(SELECT_MORE.id, &mut session);
    assert_eq!(selected(&session, object), [(0, 0, Part::Point)]);
    // Hide Unselected hides all but the first point.
    run(HIDE_UNSELECTED.id, &mut session);
    let hidden = path(&session, object);
    let shown = koebi_geom::shown_points(&hidden);
    assert_eq!(shown, [(0, 0)]);
    assert!(!find(HIDE_UNSELECTED.id).unwrap().poll(&session));
    // Revealed, the hidden points come back selected, with the one that was.
    run(REVEAL.id, &mut session);
    assert_eq!(selected(&session, object).len(), 7);
    let revealed = path(&session, object);
    assert!(
        revealed
            .subpaths
            .iter()
            .flat_map(|s| &s.anchors)
            .all(|a| !a.hidden)
    );
    // Each a step: undone, the points hide again.
    assert!(session.undo().unwrap());
    assert_eq!(path(&session, object), hidden);
}

#[test]
fn nothing_runs_outside_edit_mode_or_during_a_gesture() {
    let (mut session, object) = session();
    select(&mut session, &[at(object, 0, 1, Part::Point)]);
    session.begin(koebi_doc::session::Owner(1), "Move").unwrap();
    assert!(!find(SELECT_MORE.id).unwrap().poll(&session));
    session.cancel(koebi_doc::session::Owner(1));
    session.set_mode(Mode::Object).unwrap();
    for operation in &OPERATIONS {
        assert!(!operation.poll(&session), "{}", operation.action().id);
    }
}

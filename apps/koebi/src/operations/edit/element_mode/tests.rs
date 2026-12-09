use koebi_doc::NodeId;
use koebi_doc::ops::{self, Shape};
use koebi_doc::session::Element;
use koebi_geom::{Anchor, Path, Point, Spline, Subpath};

use super::*;
use crate::operations::{find, run};

/// A subpath of corners at `points`.
fn corners(points: &[(f64, f64)], closed: bool) -> Subpath {
    Subpath {
        anchors: points
            .iter()
            .map(|&(x, y)| Anchor::corner(Point::new(x, y)))
            .collect(),
        closed,
        spline: Spline::Bezier,
    }
}

/// A session in Edit mode over a path object of a closed square (subpath 0) and an open line
/// of three points (subpath 1), the path selected.
fn session() -> (Session, NodeId) {
    let (mut document, page) = ops::new_document().unwrap();
    let path = Path {
        subpaths: vec![
            corners(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)], true),
            corners(&[(20.0, 0.0), (30.0, 0.0), (40.0, 0.0)], false),
        ],
    };
    let object = ops::add_shape(&mut document, page.stack, Shape::Path(path)).unwrap();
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

/// Selects `elements` alone, the first active.
fn select(session: &mut Session, elements: &[Element]) {
    let mut selection = session.selection().clone();
    selection.clear_elements();
    for &element in elements {
        selection.select_element(element);
    }
    selection.set_active_element(elements.first().copied());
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

#[test]
fn the_modes_poll_in_edit_mode_for_another_mode() {
    let (mut session, _) = session();
    assert_eq!(session.context().element_mode, ElementMode::Point);
    assert!(!find(POINTS.id).unwrap().poll(&session));
    assert!(find(SEGMENTS.id).unwrap().poll(&session));
    assert!(find(FACES.id).unwrap().poll(&session));
    assert_eq!(run(FACES.id, &mut session), Some(Outcome::Done(None)));
    assert_eq!(session.context().element_mode, ElementMode::Face);
    assert!(!find(FACES.id).unwrap().poll(&session));
    // Object mode keeps the mode, and polls none.
    session.set_mode(Mode::Object).unwrap();
    assert!(!find(POINTS.id).unwrap().poll(&session));
    assert_eq!(session.context().element_mode, ElementMode::Face);
}

#[test]
fn going_up_keeps_the_points_of_whole_segments_then_of_whole_faces() {
    let (mut session, object) = session();
    // Two neighbours of the square with a handle, and a lone point of the line.
    select(
        &mut session,
        &[
            at(object, 0, 1, Part::Point),
            at(object, 0, 1, Part::Out),
            at(object, 0, 2, Part::Point),
            at(object, 1, 0, Part::Point),
        ],
    );
    run(SEGMENTS.id, &mut session);
    assert_eq!(
        selected(&session, object),
        [(0, 1, Part::Point), (0, 2, Part::Point)]
    );
    assert_eq!(
        session.selection().active_element(),
        Some(at(object, 0, 1, Part::Point))
    );
    // One segment of the square is no face: nothing is left.
    run(FACES.id, &mut session);
    assert_eq!(selected(&session, object), []);
    // The whole square and a segment of the line: the square stays.
    run(POINTS.id, &mut session);
    let mut all: Vec<Element> = (0..4).map(|a| at(object, 0, a, Part::Point)).collect();
    all.extend([at(object, 1, 0, Part::Point), at(object, 1, 1, Part::Point)]);
    select(&mut session, &all);
    run(FACES.id, &mut session);
    assert_eq!(
        selected(&session, object),
        (0..4).map(|a| (0, a, Part::Point)).collect::<Vec<_>>()
    );
}

#[test]
fn going_down_keeps_the_selection() {
    let (mut session, object) = session();
    run(FACES.id, &mut session);
    let square: Vec<Element> = (0..4).map(|a| at(object, 0, a, Part::Point)).collect();
    select(&mut session, &square);
    let before = session.selection().clone();
    run(SEGMENTS.id, &mut session);
    assert_eq!(*session.selection(), before);
    run(POINTS.id, &mut session);
    assert_eq!(*session.selection(), before);
    assert_eq!(session.context().element_mode, ElementMode::Point);
}

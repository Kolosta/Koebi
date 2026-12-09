//! Where curves go: new objects, and paths edited.

use core::num::NonZeroU32;

use koebi_geom::{Junction, Vector};

use super::*;

/// The path object drawn into.
const OBJECT: NodeId = NodeId(7);

/// An open Bézier subpath through `points`, corners.
fn open(points: &[(f64, f64)]) -> Subpath {
    Subpath {
        anchors: points
            .iter()
            .map(|&(x, y)| Anchor::corner(Point::new(x, y)))
            .collect(),
        closed: false,
        spline: Spline::Bezier,
    }
}

/// A curve drawn through `points` (document units).
fn drawn(points: &[(f64, f64)]) -> Path {
    Path {
        subpaths: vec![open(points)],
    }
}

/// Drawing into a path of `subpaths`, placed 100 units right in the document, as `join` says.
fn into(subpaths: Vec<Subpath>, join: Join) -> Host {
    let world = Affine::translate(Vector::new(100.0, 0.0));
    Host {
        object: OBJECT,
        target: Target::Path {
            base: Arc::new(Path { subpaths }),
            world,
            to_local: world.inverse().unwrap(),
            join,
        },
    }
}

fn positions(subpath: &Subpath) -> Vec<(f64, f64)> {
    let position = |anchor: &Anchor| (anchor.position.x, anchor.position.y);
    subpath.anchors.iter().map(position).collect()
}

/// The point `anchor` of subpath `subpath` of the object drawn into.
fn point(subpath: u32, anchor: u32) -> Element {
    Element {
        object: OBJECT,
        subpath,
        anchor,
        part: Part::Point,
    }
}

fn junction(id: u32) -> Option<Junction> {
    NonZeroU32::new(id).map(Junction)
}

#[test]
fn a_new_object_takes_the_curve_from_its_first_point_and_closes_on_it() {
    let host = Host {
        object: OBJECT,
        target: Target::Object {
            origin: Point::new(10.0, 20.0),
        },
    };
    let curve = drawn(&[(10.0, 20.0), (30.0, 50.0)]);
    let path = host.path(&curve);
    assert_eq!(positions(&path.subpaths[0]), [(0.0, 0.0), (20.0, 30.0)]);
    assert_eq!(placed(&curve, Point::new(10.0, 20.0)), path);
    assert_eq!(host.closure(), Closure::First);
    // A new object is selected whole, not by a point.
    assert_eq!(host.last_point(&curve), None);
}

#[test]
fn a_curve_apart_is_a_new_subpath_in_the_paths_own_space() {
    let host = into(vec![open(&[(0.0, 0.0), (10.0, 0.0)])], Join::Apart);
    let curve = drawn(&[(150.0, 10.0), (160.0, 20.0)]);
    let path = host.path(&curve);
    assert_eq!(path.subpaths.len(), 2);
    assert_eq!(positions(&path.subpaths[0]), [(0.0, 0.0), (10.0, 0.0)]);
    assert_eq!(positions(&path.subpaths[1]), [(50.0, 10.0), (60.0, 20.0)]);
    assert_eq!(host.closure(), Closure::First);
    assert_eq!(host.last_point(&curve), Some(point(1, 1)));
}

#[test]
fn a_curve_from_the_last_point_goes_on_and_closes_onto_the_first() {
    let base = open(&[(0.0, 0.0), (10.0, 0.0), (20.0, 0.0)]);
    let host = into(
        vec![base],
        Join::End {
            subpath: 0,
            start: false,
        },
    );
    // The curve starts on the end it goes on from.
    let curve = drawn(&[(120.0, 0.0), (130.0, 10.0)]);
    let path = host.path(&curve);
    assert_eq!(path.subpaths.len(), 1);
    let expected = [(0.0, 0.0), (10.0, 0.0), (20.0, 0.0), (30.0, 10.0)];
    assert_eq!(positions(&path.subpaths[0]), expected);
    assert_eq!(host.last_point(&curve), Some(point(0, 3)));
    // A click on the other end closes onto it, two points of the subpath before the curve's.
    let Closure::Onto { anchor, before } = host.closure() else {
        panic!("{:?} does not close onto the other end", host.closure());
    };
    assert_eq!(anchor.position, Point::new(100.0, 0.0));
    assert_eq!(before, 2);
    let mut closed = curve;
    closed.subpaths[0].closed = true;
    assert!(host.path(&closed).subpaths[0].closed);
}

#[test]
fn a_curve_from_the_first_point_goes_on_before_it_the_other_way() {
    let mut base = open(&[(0.0, 0.0), (10.0, 0.0), (20.0, 0.0)]);
    base.anchors[2].handle_in = Some(Vector::new(-4.0, 0.0));
    let host = into(
        vec![base],
        Join::End {
            subpath: 0,
            start: true,
        },
    );
    // Drawn away from the first point, its handles the way it is drawn.
    let mut curve = drawn(&[(100.0, 0.0), (90.0, 10.0)]);
    curve.subpaths[0].anchors[1].handle_in = Some(Vector::new(5.0, 0.0));
    let path = host.path(&curve);
    let expected = [(-10.0, 10.0), (0.0, 0.0), (10.0, 0.0), (20.0, 0.0)];
    assert_eq!(positions(&path.subpaths[0]), expected);
    // The way the subpath goes, the handle coming in to the curve's point goes out of it.
    let first = path.subpaths[0].anchors[0];
    assert_eq!(
        (first.handle_in, first.handle_out),
        (None, Some(Vector::new(5.0, 0.0)))
    );
    assert_eq!(host.last_point(&curve), Some(point(0, 0)));
    // The other end is the last point, its handles the way the curve is drawn.
    let Closure::Onto { anchor, before } = host.closure() else {
        panic!("{:?} does not close onto the other end", host.closure());
    };
    assert_eq!(anchor.position, Point::new(120.0, 0.0));
    assert_eq!(anchor.handle_out, Some(Vector::new(-4.0, 0.0)));
    assert_eq!(before, 2);
}

#[test]
fn a_branch_shares_a_junction_with_its_point_and_never_closes() {
    let host = into(
        vec![open(&[(0.0, 0.0), (10.0, 0.0), (20.0, 0.0)])],
        Join::Branch { from: (0, 1) },
    );
    let curve = drawn(&[(110.0, 0.0), (110.0, 30.0)]);
    let path = host.path(&curve);
    assert_eq!(path.subpaths.len(), 2);
    let shared = path.subpaths[0].anchors[1].junction;
    assert!(shared.is_some());
    assert_eq!(path.subpaths[1].anchors[0].junction, shared);
    assert_eq!(positions(&path.subpaths[1]), [(10.0, 0.0), (10.0, 30.0)]);
    assert_eq!(host.closure(), Closure::Never);
    assert_eq!(host.last_point(&curve), Some(point(1, 1)));
}

#[test]
fn an_end_gone_on_from_keeps_its_junction() {
    let mut trunk = open(&[(0.0, 0.0), (10.0, 0.0)]);
    let mut branch = open(&[(0.0, 0.0), (0.0, 10.0)]);
    trunk.anchors[0].junction = junction(4);
    branch.anchors[0].junction = junction(4);
    let host = into(
        vec![trunk, branch],
        Join::End {
            subpath: 0,
            start: true,
        },
    );
    let path = host.path(&drawn(&[(100.0, 0.0), (90.0, 5.0)]));
    let trunk = &path.subpaths[0];
    assert_eq!(positions(trunk), [(-10.0, 5.0), (0.0, 0.0), (10.0, 0.0)]);
    assert_eq!(trunk.anchors[1].junction, junction(4));
    assert_eq!(path.subpaths[1].anchors[0].junction, junction(4));
}

#[test]
fn another_branch_from_a_junction_joins_it() {
    let mut trunk = open(&[(0.0, 0.0), (10.0, 0.0), (20.0, 0.0)]);
    let mut branch = open(&[(10.0, 0.0), (10.0, -30.0)]);
    trunk.anchors[1].junction = junction(4);
    branch.anchors[0].junction = junction(4);
    let host = into(vec![trunk, branch], Join::Branch { from: (0, 1) });
    let path = host.path(&drawn(&[(110.0, 0.0), (110.0, 30.0)]));
    let starts = path
        .subpaths
        .iter()
        .map(|subpath| subpath.anchors[0].junction);
    assert_eq!(starts.skip(1).collect::<Vec<_>>(), [junction(4); 2]);
    assert_eq!(path.subpaths[0].anchors[1].junction, junction(4));
}

#[test]
fn the_curves_other_subpaths_come_after_the_paths() {
    let host = into(
        vec![open(&[(0.0, 0.0), (10.0, 0.0)])],
        Join::End {
            subpath: 0,
            start: false,
        },
    );
    let curve = Path {
        subpaths: vec![
            open(&[(110.0, 0.0), (120.0, 0.0)]),
            open(&[(150.0, 50.0), (160.0, 50.0), (170.0, 60.0)]),
        ],
    };
    let path = host.path(&curve);
    assert_eq!(path.subpaths.len(), 2);
    assert_eq!(path.subpaths[0].anchors.len(), 3);
    let expected = [(50.0, 50.0), (60.0, 50.0), (70.0, 60.0)];
    assert_eq!(positions(&path.subpaths[1]), expected);
    assert_eq!(host.last_point(&curve), Some(point(1, 2)));
}

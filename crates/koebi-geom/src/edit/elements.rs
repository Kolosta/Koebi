//! Edit mode's segments and faces: what its Segment and Face modes pick, show and select
//! whole.
//!
//! - **A segment** runs between two anchors that follow each other in a subpath, and from the
//!   last to the first of a closed one ([`SegmentAt`]). Edit mode shows it as the curve between
//!   them for a Bézier or a polyline, and as the side of the control polygon for a NURBS curve,
//!   whose points are not on the curve ([`Path::edit_segment`]).
//! - **A face** is a closed subpath of two anchors or more; its dot lies at the mean of its
//!   points ([`Path::face_center`]), and a point lies inside it when its segments wind around
//!   it ([`Path::face_winding`]). Open subpaths have neither.
//! - **The segments are the subpath's pairs** of anchors, as it draws them ([`Subpath::pair`]),
//!   so that the segment Edit mode shows cannot drift from the curve drawn.
//! - **Both are made of points:** a segment is selected when its two points are, a face when
//!   all its points are, the members of a junction counting as one. Going from points to
//!   segments or faces keeps only the points of those whole ([`select_segments`],
//!   [`select_faces`]).
//! - **What has a hidden point** is neither shown nor picked ([`shown_segments`],
//!   [`shown_faces`]); these allocate nothing, for the frames that draw them.

use super::junctions::joined;
use super::select::{At, Leads, hidden, points};
use crate::path::{Path, Subpath};
use crate::segment::Segment;
use crate::{Point, Vector};

/// A segment of a path, for Edit mode: its subpath, and the anchors it runs from and to (the
/// first again where a closed subpath closes).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SegmentAt {
    /// The subpath's index.
    pub subpath: usize,
    /// The anchor it starts at.
    pub from: usize,
    /// The anchor it ends at.
    pub to: usize,
}

impl SegmentAt {
    /// Its two ends, by subpath and anchor index.
    #[must_use]
    pub const fn ends(self) -> [(usize, usize); 2] {
        [(self.subpath, self.from), (self.subpath, self.to)]
    }
}

/// Every segment of `path`, hidden ends or not, in the path's order.
fn segments(path: &Path) -> impl Iterator<Item = SegmentAt> + '_ {
    path.subpaths
        .iter()
        .enumerate()
        .flat_map(|(subpath, anchors)| {
            let count = anchors.anchors.len();
            (0..anchors.pair_count()).map(move |from| SegmentAt {
                subpath,
                from,
                to: (from + 1) % count,
            })
        })
}

/// Whether `subpath` is a face: closed, of two anchors or more.
fn is_face(subpath: &Subpath) -> bool {
    subpath.closed && subpath.anchors.len() > 1
}

/// The segments of `path` Edit mode shows: those neither of whose ends is hidden, in the
/// path's order.
pub fn shown_segments(path: &Path) -> impl Iterator<Item = SegmentAt> + '_ {
    segments(path).filter(|at| at.ends().iter().all(|&end| !hidden(path, end)))
}

/// The faces of `path` Edit mode shows, by subpath index: its closed subpaths of two anchors
/// or more, none hidden.
pub fn shown_faces(path: &Path) -> impl Iterator<Item = usize> + '_ {
    path.subpaths
        .iter()
        .enumerate()
        .filter(|(_, subpath)| {
            is_face(subpath) && subpath.anchors.iter().all(|anchor| !anchor.hidden)
        })
        .map(|(index, _)| index)
}

impl Path {
    /// The segment Edit mode shows at `at`: the curve between its anchors for a Bézier, a line
    /// for a polyline or a side of a NURBS curve's control polygon. `None` when there is no
    /// such segment: its anchors do not follow each other.
    #[must_use]
    pub fn edit_segment(&self, at: SegmentAt) -> Option<Segment> {
        let subpath = self.subpaths.get(at.subpath)?;
        let next = (at.from + 1) % subpath.anchors.len().max(1);
        (at.to == next).then(|| subpath.pair(at.from)).flatten()
    }

    /// Where Face mode shows the dot of face `subpath`: the mean of its points. `None` when it
    /// is no face: no such subpath, an open one, or one of fewer than two anchors.
    #[must_use]
    pub fn face_center(&self, subpath: usize) -> Option<Point> {
        let anchors = &self.subpaths.get(subpath).filter(|s| is_face(s))?.anchors;
        let count = f64::from(u32::try_from(anchors.len()).ok()?);
        let sum = anchors.iter().fold(Vector::ZERO, |sum, anchor| {
            sum + (anchor.position - Point::ORIGIN)
        });
        Some(Point::ORIGIN + sum / count)
    }

    /// How many times the segments of face `subpath` wind around `point`, as Edit mode shows
    /// them: not 0 when the point lies inside the face; 0 when it is no face.
    #[must_use]
    pub fn face_winding(&self, subpath: usize, point: Point) -> i32 {
        self.subpaths
            .get(subpath)
            .filter(|s| is_face(s))
            .map_or(0, |subpath| {
                (0..subpath.pair_count())
                    .filter_map(|from| subpath.pair(from))
                    .map(|segment| segment.winding(point))
                    .sum()
            })
    }
}

/// The points shown of the segments both of whose points are `selected` (by subpath and
/// anchor index): what going from points to segments keeps.
#[must_use]
pub fn select_segments(path: &Path, selected: &dyn Fn(usize, usize) -> bool) -> Vec<At> {
    let carried = joined(path, selected);
    let whole = shown_segments(path)
        .filter(|at| at.ends().iter().all(|&(s, a)| carried(s, a)))
        .flat_map(SegmentAt::ends);
    points(path, &Leads::new(path), whole)
}

/// The points of the faces all of whose points are `selected` (by subpath and anchor index):
/// what going to faces keeps.
#[must_use]
pub fn select_faces(path: &Path, selected: &dyn Fn(usize, usize) -> bool) -> Vec<At> {
    let carried = joined(path, selected);
    let whole = shown_faces(path)
        .filter(|&s| (0..path.subpaths[s].anchors.len()).all(|a| carried(s, a)))
        .flat_map(|s| (0..path.subpaths[s].anchors.len()).map(move |a| (s, a)));
    points(path, &Leads::new(path), whole)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::path::{Anchor, Spline};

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

    /// A closed square 10 wide, and an open line of three points beside it.
    fn path() -> Path {
        Path {
            subpaths: vec![
                corners(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)], true),
                corners(&[(20.0, 0.0), (30.0, 0.0), (40.0, 0.0)], false),
            ],
        }
    }

    fn at(subpath: usize, from: usize, to: usize) -> SegmentAt {
        SegmentAt { subpath, from, to }
    }

    #[test]
    fn segments_close_closed_subpaths_and_faces_are_closed_subpaths() {
        let mut path = path();
        let shown: Vec<SegmentAt> = shown_segments(&path).collect();
        assert_eq!(
            shown,
            [
                at(0, 0, 1),
                at(0, 1, 2),
                at(0, 2, 3),
                at(0, 3, 0),
                at(1, 0, 1),
                at(1, 1, 2)
            ]
        );
        assert_eq!(shown_faces(&path).collect::<Vec<_>>(), [0]);
        assert_eq!(path.face_center(0), Some(Point::new(5.0, 5.0)));
        assert_ne!(path.face_winding(0, Point::new(4.0, 6.0)), 0);
        assert_eq!(path.face_winding(0, Point::new(14.0, 6.0)), 0);
        // A hidden point takes its segments and its face away.
        path.subpaths[0].anchors[2].hidden = true;
        assert_eq!(shown_segments(&path).count(), 4);
        assert_eq!(shown_faces(&path).count(), 0);
    }

    #[test]
    fn a_bezier_segment_curves_and_a_nurbs_one_follows_the_control_polygon() {
        let mut path = path();
        path.subpaths[1].anchors[0].handle_out = Some(Vector::new(0.0, 5.0));
        let curve = path.edit_segment(at(1, 0, 1)).unwrap();
        assert!(matches!(curve, Segment::Cubic(_)));
        path.subpaths[1].spline = Spline::Nurbs {
            order: 3,
            knots: crate::NurbsKnots::default(),
        };
        let side = path.edit_segment(at(1, 0, 1)).unwrap();
        assert_eq!(
            side,
            Segment::line(Point::new(20.0, 0.0), Point::new(30.0, 0.0))
        );
        assert_eq!(path.edit_segment(at(1, 0, 7)), None);
        // Anchors that do not follow each other make no segment.
        assert_eq!(path.edit_segment(at(1, 0, 2)), None);
        assert_eq!(path.edit_segment(at(1, 2, 0)), None);
    }

    #[test]
    fn two_closed_anchors_make_two_segments_and_a_face_and_one_makes_neither() {
        let mut path = Path {
            subpaths: vec![
                corners(&[(0.0, 0.0), (10.0, 0.0)], true),
                corners(&[(20.0, 0.0)], true),
            ],
        };
        path.subpaths[0].anchors[0].handle_out = Some(Vector::new(0.0, 8.0));
        path.subpaths[0].anchors[1].handle_out = Some(Vector::new(0.0, -8.0));
        let shown: Vec<SegmentAt> = shown_segments(&path).collect();
        assert_eq!(shown, [at(0, 0, 1), at(0, 1, 0)]);
        assert_eq!(shown_faces(&path).collect::<Vec<_>>(), [0]);
        assert_ne!(path.face_winding(0, Point::new(5.0, 0.0)), 0);
        assert_eq!(path.face_center(1), None);
        assert_eq!(path.face_winding(1, Point::new(20.0, 0.0)), 0);
        // An open subpath is no face either.
        path.subpaths[0].closed = false;
        assert_eq!(path.face_center(0), None);
        assert_eq!(path.face_winding(0, Point::new(5.0, 0.0)), 0);
    }

    #[test]
    fn a_junction_counts_once_its_followers_standing_for_their_lead() {
        // A branch from the square's second corner, its start following that corner.
        let mut path = path();
        let junction = Some(path.new_junction());
        path.subpaths[0].anchors[1].junction = junction;
        path.subpaths[1].anchors[0].position = Point::new(10.0, 0.0);
        path.subpaths[1].anchors[0].junction = junction;
        // The corner and the branch's second point: the branch's first segment, as the lead.
        let selected = |s: usize, a: usize| matches!((s, a), (0 | 1, 1));
        assert_eq!(select_segments(&path, &selected), [(0, 1), (1, 1)]);
        // The square's points, one through the branch's start: the square is whole.
        let square = |s: usize, a: usize| matches!((s, a), (0, 0 | 2 | 3) | (1, 0));
        assert_eq!(
            select_faces(&path, &square),
            [(0, 0), (0, 1), (0, 2), (0, 3)]
        );
    }

    #[test]
    fn going_to_segments_or_faces_keeps_the_points_of_those_whole() {
        let path = path();
        // Three corners of the square and the line's first point.
        let selected = |s: usize, a: usize| matches!((s, a), (0, 0..=2) | (1, 0));
        assert_eq!(select_segments(&path, &selected), [(0, 0), (0, 1), (0, 2)]);
        assert_eq!(select_faces(&path, &selected), []);
        let all = |s: usize, _: usize| s == 0;
        assert_eq!(select_faces(&path, &all), [(0, 0), (0, 1), (0, 2), (0, 3)]);
    }
}

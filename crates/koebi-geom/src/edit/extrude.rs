//! Extruding a path from one of its anchors ([`extrude`]): a new point that starts on the anchor,
//! for a gesture to carry where the pointer goes.
//!
//! - **From an open end:** a new end beyond it ([`Extrusion::Outward`]), or a new point in the
//!   segment it ends.
//! - **From any other anchor:** a new point in the segment on the pointer's side
//!   ([`Extrusion::Before`], [`Extrusion::After`]), or a branch: a new subpath growing from the
//!   anchor, a [`Junction`](crate::Junction) joining them ([`Extrusion::Branch`]).
//! - **The new point is a copy of the anchor,** its handles and kind with it, so that the curve
//!   goes on as it went. A branch's first point is a vector anchor: the branch leaves straight.
//! - **What an anchor allows** comes from [`extrusions`], the one that suits the pointer's
//!   direction first; Edit mode's E takes the next each time it is pressed again.

use crate::path::{Anchor, HandleKind, Path, Subpath};
use crate::{Point, Vector};

/// How an extrusion adds its point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extrusion {
    /// A new end, beyond an open end of the subpath.
    Outward,
    /// A new point in the segment from the anchor before.
    Before,
    /// A new point in the segment to the anchor after.
    After,
    /// A new subpath growing from the anchor, its first point joined to it by a junction.
    Branch,
}

/// The extrusions the anchor `anchor` of subpath `subpath` allows, the one that suits `toward`
/// (a direction from the anchor, where the pointer lies) first:
///
/// - **an open end:** outward, unless `toward` points along its segment, then into it;
/// - **any other anchor:** into the segment on `toward`'s side, then a branch;
/// - **a lone anchor:** outward.
///
/// Empty when there is no such anchor.
#[must_use]
pub fn extrusions(
    path: &Path,
    (subpath, anchor): (usize, usize),
    toward: Vector,
) -> &'static [Extrusion] {
    use Extrusion::{After, Before, Branch, Outward};
    let Some(subpath) = path.subpaths.get(subpath) else {
        return &[];
    };
    let Some(at) = subpath.anchors.get(anchor).map(|anchor| anchor.position) else {
        return &[];
    };
    if subpath.anchors.len() == 1 {
        return &[Outward];
    }
    // How far `toward` goes along the direction to a neighbour.
    let along = |neighbour: Option<Point>| {
        neighbour
            .and_then(|neighbour| (neighbour - at).normalized())
            .map_or(0.0, |direction| direction.dot(toward))
    };
    match subpath.neighbours(anchor) {
        (None, after @ Some(_)) if along(after) > 0.0 => &[After, Outward],
        (None, _) => &[Outward, After],
        (before @ Some(_), None) if along(before) > 0.0 => &[Before, Outward],
        (_, None) => &[Outward, Before],
        (before, after) if along(before) > along(after) => &[Before, Branch],
        _ => &[After, Branch],
    }
}

/// Extrudes the anchor `anchor` of subpath `subpath` as `how` says, the new point a copy of the
/// anchor (but for its junction); returns where it went, by subpath and anchor index. Inserting
/// shifts the anchors after it in its subpath; a branch is a new subpath at the end. `None`,
/// the path unchanged, when there is no such anchor or it does not allow `how`.
pub fn extrude(
    path: &mut Path,
    (subpath, anchor): (usize, usize),
    how: Extrusion,
) -> Option<(usize, usize)> {
    let at = path.subpaths.get(subpath)?;
    let source = *at.anchors.get(anchor)?;
    let copy = Anchor {
        junction: None,
        ..source
    };
    let (count, open) = (at.anchors.len(), !at.closed);
    let index = match how {
        Extrusion::Outward if count == 1 => 1,
        Extrusion::Outward if open && anchor == 0 => 0,
        Extrusion::Outward if open && anchor + 1 == count => count,
        Extrusion::Before if anchor > 0 || !open => anchor,
        Extrusion::After if anchor + 1 < count || !open => anchor + 1,
        Extrusion::Branch => {
            let junction = source.junction.unwrap_or_else(|| path.new_junction());
            path.subpaths[subpath].anchors[anchor].junction = Some(junction);
            let start = Anchor {
                kind: HandleKind::Vector,
                junction: Some(junction),
                ..Anchor::corner(source.position)
            };
            let spline = path.subpaths[subpath].spline;
            path.subpaths.push(Subpath {
                anchors: vec![start, copy],
                closed: false,
                spline,
            });
            path.settle();
            return Some((path.subpaths.len() - 1, 1));
        }
        Extrusion::Outward | Extrusion::Before | Extrusion::After => return None,
    };
    path.subpaths[subpath].anchors.insert(index, copy);
    path.settle();
    Some((subpath, index))
}

#[cfg(test)]
mod tests {
    use super::Extrusion::{After, Before, Branch, Outward};
    use super::*;
    use crate::path::Spline;

    /// An open curve of three points along x, the middle one with handles.
    fn curve() -> Path {
        let mut middle = Anchor::symmetric(Point::new(10.0, 0.0), Vector::new(2.0, 1.0));
        middle.kind = HandleKind::Smooth;
        Path {
            subpaths: vec![Subpath {
                anchors: vec![
                    Anchor::corner(Point::new(0.0, 0.0)),
                    middle,
                    Anchor::corner(Point::new(20.0, 0.0)),
                ],
                closed: false,
                spline: Spline::Bezier,
            }],
        }
    }

    #[test]
    fn the_pointers_direction_orders_what_an_anchor_allows() {
        let path = curve();
        let (left, right) = (Vector::new(-1.0, 0.2), Vector::new(1.0, 0.2));
        // Ends: outward, unless the pointer lies along the segment.
        assert_eq!(extrusions(&path, (0, 0), left), [Outward, After]);
        assert_eq!(extrusions(&path, (0, 0), right), [After, Outward]);
        assert_eq!(extrusions(&path, (0, 2), right), [Outward, Before]);
        assert_eq!(extrusions(&path, (0, 2), left), [Before, Outward]);
        // Inside: the segment on the pointer's side, then a branch.
        assert_eq!(extrusions(&path, (0, 1), left), [Before, Branch]);
        assert_eq!(extrusions(&path, (0, 1), right), [After, Branch]);
        // Every anchor of a closed subpath is inside: here a triangle, its first point between
        // the last along x and the middle one above.
        let mut closed = curve();
        closed.subpaths[0].closed = true;
        closed.subpaths[0].anchors[1].position = Point::new(10.0, -10.0);
        assert_eq!(extrusions(&closed, (0, 0), right), [Before, Branch]);
        assert_eq!(
            extrusions(&closed, (0, 0), Vector::new(0.0, -1.0)),
            [After, Branch]
        );
        assert_eq!(extrusions(&path, (0, 3), left), []);
        assert_eq!(extrusions(&path, (1, 0), left), []);
    }

    #[test]
    fn a_new_point_copies_its_anchor_beyond_an_end_or_into_a_segment() {
        let source = curve().subpaths[0].anchors[1];
        let mut path = curve();
        // Into the segment after the middle point: a copy of it, its handles kept.
        assert_eq!(extrude(&mut path, (0, 1), After), Some((0, 2)));
        assert_eq!(path.subpaths[0].anchors[2], source);
        assert_eq!(path.subpaths[0].anchors.len(), 4);
        let mut path = curve();
        assert_eq!(extrude(&mut path, (0, 1), Before), Some((0, 1)));
        assert_eq!(path.subpaths[0].anchors[2], source);
        // Outward from either end.
        let mut path = curve();
        assert_eq!(extrude(&mut path, (0, 2), Outward), Some((0, 3)));
        assert_eq!(path.subpaths[0].anchors[3].position, Point::new(20.0, 0.0));
        assert_eq!(extrude(&mut path, (0, 0), Outward), Some((0, 0)));
        assert_eq!(path.subpaths[0].anchors.len(), 5);
        // Past the end of a closed subpath, into its closing segment.
        let mut closed = curve();
        closed.subpaths[0].closed = true;
        assert_eq!(extrude(&mut closed, (0, 2), After), Some((0, 3)));
        // What the anchor does not allow leaves the path.
        let mut path = curve();
        assert_eq!(extrude(&mut path, (0, 1), Outward), None);
        assert_eq!(extrude(&mut path, (0, 0), Before), None);
        assert_eq!(extrude(&mut closed, (0, 0), Outward), None);
        assert_eq!(path, curve());
    }

    #[test]
    fn a_branch_grows_from_its_anchor_through_a_junction() {
        let mut path = curve();
        assert_eq!(extrude(&mut path, (0, 1), Branch), Some((1, 1)));
        let junction = path.subpaths[0].anchors[1].junction;
        assert!(junction.is_some());
        let branch = &path.subpaths[1];
        assert_eq!(branch.spline, Spline::Bezier);
        assert!(!branch.closed);
        // Its start: a vector anchor of the junction, its handle a third toward the new point
        // (on it, as long as the new point has not moved).
        assert_eq!(branch.anchors[0].junction, junction);
        assert_eq!(branch.anchors[0].kind, HandleKind::Vector);
        assert_eq!(branch.anchors[0].position, Point::new(10.0, 0.0));
        assert_eq!(branch.anchors[1].junction, None);
        assert_eq!(branch.anchors[1].kind, HandleKind::Smooth);
        // A second branch from the same point joins the same junction.
        assert_eq!(extrude(&mut path, (0, 1), Branch), Some((2, 1)));
        assert_eq!(path.subpaths[2].anchors[0].junction, junction);
        assert!(!path.is_lead(2, 0));
    }

    #[test]
    fn an_automatic_anchor_extruded_onto_itself_settles() {
        let mut path = curve();
        path.subpaths[0].anchors[2].kind = HandleKind::Auto;
        assert_eq!(extrude(&mut path, (0, 2), Outward), Some((0, 3)));
        let [.., before, last] = path.subpaths[0].anchors[..] else {
            panic!("four anchors");
        };
        assert_eq!(last.position, before.position);
        assert!(
            [before, last]
                .iter()
                .flat_map(|anchor| [anchor.handle_in, anchor.handle_out])
                .flatten()
                .all(|handle| handle.x.is_finite() && handle.y.is_finite())
        );
    }
}

//! Junctions ([`Junction`]): anchors of several subpaths that are one point, where a branch grows
//! from a curve ([`super::extrude`]).
//!
//! - **One point:** the members of a junction lie where its lead lies, the first of them in the
//!   path's order, and are hidden when it is. [`Path::settle`] puts them back there after every
//!   edit, and dissolves a junction left with one member.
//! - **Selected together:** an edit takes every member of a junction as selected when one of
//!   them is ([`joined`], [`joined_groups`]), so that moving, deleting or merging the point
//!   does it to the whole junction. Edits of whole subpaths (their spline, closing them, a
//!   polyline taking handles) change the subpaths of the anchors selected themselves: a branch
//!   keeps its own. Edit mode shows and picks the lead alone ([`Path::is_lead`],
//!   [`Path::followers`]).

use core::num::NonZeroU32;

use crate::Affine;
use crate::path::{Junction, Path};

impl Path {
    /// Puts back what every edit keeps: the members of each junction where its lead lies and
    /// hidden as it is (a junction of one member is dissolved), then the automatic anchors'
    /// handles, set from their neighbours ([`crate::Subpath::settle_handles`]).
    pub fn settle(&mut self) {
        self.settle_junctions();
        for subpath in &mut self.subpaths {
            subpath.settle_handles();
        }
    }

    /// The members of every junction, by junction and then in the path's order.
    pub(super) fn members(&self) -> Vec<(Junction, usize, usize)> {
        let mut members: Vec<_> = self
            .subpaths
            .iter()
            .enumerate()
            .flat_map(|(s, subpath)| {
                subpath
                    .anchors
                    .iter()
                    .enumerate()
                    .filter_map(move |(a, anchor)| Some((anchor.junction?, s, a)))
            })
            .collect();
        members.sort_unstable();
        members
    }

    /// Each junction's members at its lead's position, hidden as it is; a lone member is no
    /// junction.
    fn settle_junctions(&mut self) {
        let members = self.members();
        for group in members.chunk_by(|a, b| a.0 == b.0) {
            let (_, s, a) = group[0];
            if let [_] = group {
                self.subpaths[s].anchors[a].junction = None;
                continue;
            }
            let lead = self.subpaths[s].anchors[a];
            for &(_, s, a) in &group[1..] {
                let member = &mut self.subpaths[s].anchors[a];
                member.position = lead.position;
                member.hidden = lead.hidden;
            }
        }
    }

    /// Appends the subpaths of `other`, placed by `by`: what joining two paths into one does.
    /// Their junctions stay apart from this path's, renumbered past the greatest of them; one
    /// that cannot be (past the last number) lets its members go. Automatic and vector handles
    /// are worked out again from their neighbours once placed: a stretch keeps their rule.
    pub fn append(&mut self, other: &Self, by: Affine) {
        let anchors = self.subpaths.iter().flat_map(|subpath| &subpath.anchors);
        let past = anchors
            .filter_map(|anchor| anchor.junction)
            .map(|junction| junction.0.get())
            .max()
            .unwrap_or(0);
        for subpath in &other.subpaths {
            let mut placed = subpath.clone();
            for anchor in &mut placed.anchors {
                *anchor = anchor.transformed(by);
                anchor.junction = anchor
                    .junction
                    .and_then(|junction| junction.0.checked_add(past))
                    .map(Junction);
            }
            self.subpaths.push(placed);
        }
        self.settle();
    }

    /// A junction no anchor is a member of: the least such.
    #[must_use]
    pub fn new_junction(&self) -> Junction {
        let mut used: Vec<u32> = self
            .subpaths
            .iter()
            .flat_map(|subpath| &subpath.anchors)
            .filter_map(|anchor| anchor.junction.map(|junction| junction.0.get()))
            .collect();
        used.sort_unstable();
        used.dedup();
        // The first gap in 1, 2, 3…: past as many ids as are in use from 1 on, without a gap.
        let taken = used
            .iter()
            .zip(1..)
            .take_while(|&(&used, wanted)| used == wanted);
        let taken = u32::try_from(taken.count()).unwrap_or(u32::MAX);
        Junction(NonZeroU32::MIN.saturating_add(taken))
    }

    /// The members of junctions other than their leads, each with its lead, in the path's
    /// order: the anchors whose points Edit mode does not show.
    #[must_use]
    pub fn followers(&self) -> Vec<((usize, usize), (usize, usize))> {
        let members = self.members();
        let mut followers: Vec<_> = members
            .chunk_by(|a, b| a.0 == b.0)
            .flat_map(|group| {
                let (_, s, a) = group[0];
                group[1..]
                    .iter()
                    .map(move |&(_, fs, fa)| ((fs, fa), (s, a)))
            })
            .collect();
        followers.sort_unstable();
        followers
    }

    /// Whether the anchor `anchor` of subpath `subpath` stands for its point: it is no
    /// junction's member, or its junction's lead. Edit mode shows and picks these alone.
    #[must_use]
    pub fn is_lead(&self, subpath: usize, anchor: usize) -> bool {
        let Some(junction) = self
            .subpaths
            .get(subpath)
            .and_then(|s| s.anchors.get(anchor))
            .and_then(|anchor| anchor.junction)
        else {
            return true;
        };
        !self.subpaths.iter().enumerate().any(|(s, other)| {
            other
                .anchors
                .iter()
                .enumerate()
                .any(|(a, member)| (s, a) < (subpath, anchor) && member.junction == Some(junction))
        })
    }
}

/// What the junctions of a path give their members: each member of a junction, the value of
/// its first member that has one. It holds what it needs of the path, so that an edit may change
/// the path meanwhile.
struct Joined<T> {
    /// The members of the junctions that have a value, in the path's order, with it.
    members: Vec<((usize, usize), T)>,
}

impl<T: Copy> Joined<T> {
    /// What the junctions of `path` give, `of` giving an anchor's own value by subpath and
    /// anchor index.
    fn new(path: &Path, of: impl Fn(usize, usize) -> Option<T>) -> Self {
        let members = path.members();
        let mut values: Vec<(Junction, T)> = Vec::new();
        for &(junction, s, a) in &members {
            if values.last().is_some_and(|&(last, _)| last == junction) {
                continue;
            }
            if let Some(value) = of(s, a) {
                values.push((junction, value));
            }
        }
        let mut members: Vec<_> = members
            .into_iter()
            .filter_map(|(junction, s, a)| {
                let found = values.binary_search_by_key(&junction, |&(junction, _)| junction);
                found.ok().map(|index| ((s, a), values[index].1))
            })
            .collect();
        members.sort_unstable_by_key(|&(at, _)| at);
        Self { members }
    }

    /// What the anchor `a` of subpath `s` takes from its junction.
    fn get(&self, s: usize, a: usize) -> Option<T> {
        let found = self.members.binary_search_by_key(&(s, a), |&(at, _)| at);
        found.ok().map(|index| self.members[index].1)
    }
}

/// The anchors of `path` an edit takes as selected when `selected` says which are (by subpath
/// and anchor index): those, and every member of a junction one of whose members is. The
/// anchors a gesture moves, for one.
pub fn joined<'a>(
    path: &Path,
    selected: &'a dyn Fn(usize, usize) -> bool,
) -> impl Fn(usize, usize) -> bool + 'a {
    let joined = Joined::new(path, |s, a| selected(s, a).then_some(()));
    move |s, a| selected(s, a) || joined.get(s, a).is_some()
}

/// The groups of a merge of `path`'s anchors when `group` gives an anchor's own: the members of
/// a junction go in the group of its first member in one, unless in one of their own.
pub(crate) fn joined_groups<'a>(
    path: &Path,
    group: &'a dyn Fn(usize, usize) -> Option<usize>,
) -> impl Fn(usize, usize) -> Option<usize> + 'a {
    let joined = Joined::new(path, group);
    move |s, a| group(s, a).or_else(|| joined.get(s, a))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{
        Part, delete_points, map_parts, merge, set_handle_kind, set_spline, toggle_cyclic,
    };
    use crate::path::{Anchor, HandleKind, Spline, SplineKind, Subpath};
    use crate::{Affine, Point, Vector};

    fn junction(id: u32) -> Option<Junction> {
        NonZeroU32::new(id).map(Junction)
    }

    /// A curve of three points, and a branch from its middle point.
    fn forked() -> Path {
        let at = |x: f64, y: f64| Anchor::corner(Point::new(x, y));
        let mut middle = at(10.0, 0.0);
        middle.junction = junction(1);
        let mut start = middle;
        start.handle_out = Some(Vector::new(1.0, 1.0));
        let subpath = |anchors| Subpath {
            anchors,
            closed: false,
            spline: Spline::Bezier,
        };
        Path {
            subpaths: vec![
                subpath(vec![at(0.0, 0.0), middle, at(20.0, 0.0)]),
                subpath(vec![start, at(10.0, 10.0)]),
            ],
        }
    }

    #[test]
    fn members_settle_at_their_lead_and_a_lone_member_is_no_junction() {
        let mut path = forked();
        path.subpaths[1].anchors[0].position = Point::new(3.0, 4.0);
        path.settle();
        assert_eq!(path.subpaths[1].anchors[0].position, Point::new(10.0, 0.0));
        // Each member keeps its own handles.
        assert_eq!(
            path.subpaths[1].anchors[0].handle_out,
            Some(Vector::new(1.0, 1.0))
        );
        path.subpaths[0].anchors.remove(1);
        path.settle();
        assert_eq!(path.subpaths[1].anchors[0].junction, None);
    }

    #[test]
    fn the_lead_stands_for_the_junction_and_new_junctions_are_free() {
        let mut path = forked();
        assert!(path.is_lead(0, 1));
        assert!(!path.is_lead(1, 0));
        assert!(path.is_lead(1, 1));
        assert!(path.is_lead(9, 9));
        assert_eq!(path.followers(), [((1, 0), (0, 1))]);
        assert_eq!(path.new_junction(), Junction(NonZeroU32::new(2).unwrap()));
        path.subpaths[0].anchors[1].junction = junction(2);
        path.subpaths[1].anchors[0].junction = junction(2);
        assert_eq!(path.new_junction(), Junction(NonZeroU32::MIN));
    }

    #[test]
    fn edits_take_a_junction_as_one_point() {
        let path = forked();
        // Moving the point moves the branch's start with it.
        let mut moved = Path::default();
        let selected = |s: usize, a: usize, part: Part| (s, a, part) == (0, 1, Part::Point);
        let by = Vector::new(0.0, 5.0);
        map_parts(&mut moved, &path, &selected, &|_| Affine::translate(by));
        assert_eq!(moved.subpaths[1].anchors[0].position, Point::new(10.0, 5.0));
        assert_eq!(
            moved.subpaths[1].anchors[0].handle_out,
            Some(Vector::new(1.0, 1.0))
        );
        // Deleting it deletes the branch's start too: the branch is a point alone, no
        // junction left.
        let mut deleted = path.clone();
        delete_points(&mut deleted, &|s, a| (s, a) == (0, 1));
        assert_eq!(deleted.subpaths[0].anchors.len(), 2);
        assert_eq!(deleted.subpaths[1].anchors.len(), 1);
        assert!(
            deleted
                .subpaths
                .iter()
                .flat_map(|subpath| &subpath.anchors)
                .all(|anchor| anchor.junction.is_none())
        );
    }

    /// The junction of every anchor of `path` at `point`, in the path's order.
    fn junctions_at(path: &Path, point: Point) -> Vec<Option<Junction>> {
        let anchors = path.subpaths.iter().flat_map(|subpath| &subpath.anchors);
        anchors
            .filter(|anchor| anchor.position == point)
            .map(|anchor| anchor.junction)
            .collect()
    }

    #[test]
    fn spline_changes_keep_junctions_and_leave_the_branches_their_spline() {
        let fork = Point::new(10.0, 0.0);
        let mut path = forked();
        let trunk = |s: usize, _: usize| s == 0;
        set_spline(&mut path, &trunk, SplineKind::Nurbs);
        assert_eq!(path.subpaths[1].spline, Spline::Bezier);
        assert_eq!(path.subpaths[0].anchors[3].junction, junction(1));
        set_spline(&mut path, &trunk, SplineKind::Bezier);
        assert_eq!(junctions_at(&path, fork), [junction(1); 2]);
        set_spline(&mut path, &trunk, SplineKind::Poly);
        assert_eq!(junctions_at(&path, fork), [junction(1); 2]);
        // A NURBS of other knots becomes cubics: the end it starts at keeps its junction.
        let at = |x: f64, y: f64| Anchor::corner(Point::new(x, y));
        path.subpaths[1]
            .anchors
            .extend([at(20.0, 20.0), at(30.0, 10.0)]);
        let branch = |s: usize, _: usize| s == 1;
        set_spline(&mut path, &branch, SplineKind::Poly);
        set_spline(&mut path, &branch, SplineKind::Nurbs);
        set_spline(&mut path, &branch, SplineKind::Bezier);
        assert_eq!(path.subpaths[1].spline, Spline::Bezier);
        assert_eq!(junctions_at(&path, fork), [junction(1); 2]);
    }

    #[test]
    fn merged_points_give_their_junctions_to_the_point_kept() {
        let at = |x: f64, y: f64| Anchor::corner(Point::new(x, y));
        let member = |x: f64, id: u32| Anchor {
            junction: junction(id),
            ..at(x, 0.0)
        };
        let subpath = |anchors| Subpath {
            anchors,
            closed: false,
            spline: Spline::Bezier,
        };
        // A point merged with the junction after it: the junction holds.
        let mut path = Path {
            subpaths: vec![
                subpath(vec![
                    at(0.0, 0.0),
                    at(5.0, 0.0),
                    member(10.0, 1),
                    at(20.0, 0.0),
                ]),
                subpath(vec![member(10.0, 1), at(10.0, 10.0)]),
            ],
        };
        let target = Point::new(7.5, 0.0);
        let pair = |s: usize, a: usize| (s == 0 && (a == 1 || a == 2)).then_some(0);
        merge(&mut path, &pair, &[target]);
        assert_eq!(path.subpaths[0].anchors.len(), 3);
        assert_eq!(junctions_at(&path, target), [junction(1); 2]);
        // Two junctions merged: one, every member at the point.
        let mut path = Path {
            subpaths: vec![
                subpath(vec![
                    at(0.0, 0.0),
                    member(5.0, 1),
                    member(10.0, 2),
                    at(20.0, 0.0),
                ]),
                subpath(vec![member(5.0, 1), at(5.0, 10.0)]),
                subpath(vec![member(10.0, 2), at(10.0, 10.0)]),
            ],
        };
        merge(&mut path, &pair, &[target]);
        let merged = junctions_at(&path, target);
        assert_eq!(merged.len(), 2, "{path:?}");
        assert!(merged[0].is_some());
        assert_eq!(merged[0], merged[1]);
    }

    #[test]
    fn cyclic_and_handle_kinds_leave_the_branches_their_kind() {
        let mut path = forked();
        path.subpaths[1].spline = Spline::Poly;
        path.subpaths[1].anchors[0].handle_out = None;
        toggle_cyclic(&mut path, &|s, _| s == 0);
        assert!(path.subpaths[0].closed);
        assert!(!path.subpaths[1].closed);
        set_handle_kind(&mut path, &|s, a| (s, a) == (0, 1), HandleKind::Smooth);
        assert_eq!(path.subpaths[0].anchors[1].kind, HandleKind::Smooth);
        assert_eq!(path.subpaths[1].spline, Spline::Poly);
        // A Bézier branch's member takes the kind too.
        path.subpaths[1].spline = Spline::Bezier;
        set_handle_kind(&mut path, &|s, a| (s, a) == (0, 1), HandleKind::Symmetric);
        assert_eq!(path.subpaths[1].anchors[0].kind, HandleKind::Symmetric);
    }

    #[test]
    fn an_appended_path_is_placed_its_junctions_kept_apart() {
        let mut path = forked();
        path.append(&forked(), Affine::scale(2.0, 1.0));
        assert_eq!(path.subpaths.len(), 4);
        let (fork, start) = (path.subpaths[2].anchors[1], path.subpaths[3].anchors[0]);
        assert_eq!(fork.position, Point::new(20.0, 0.0));
        assert_eq!(start.handle_out, Some(Vector::new(2.0, 1.0)));
        assert_eq!((fork.junction, start.junction), (junction(2), junction(2)));
        assert_eq!(path.subpaths[1].anchors[0].junction, junction(1));
        // Numbered up to the last junction, the path leaves none past it: those appended go.
        let mut full = forked();
        for anchor in full.subpaths.iter_mut().flat_map(|s| &mut s.anchors) {
            if anchor.junction.is_some() {
                anchor.junction = junction(u32::MAX);
            }
        }
        full.append(&forked(), Affine::IDENTITY);
        assert_eq!(full.subpaths[0].anchors[1].junction, junction(u32::MAX));
        let appended = full.subpaths[2..].iter().flat_map(|s| &s.anchors);
        assert!(appended.into_iter().all(|anchor| anchor.junction.is_none()));
    }

    #[test]
    fn one_member_selected_selects_its_junction_and_groups_it() {
        let path = forked();
        let selected = |s: usize, a: usize| (s, a) == (1, 0);
        let joined = joined(&path, &selected);
        assert!(joined(0, 1));
        assert!(joined(1, 0));
        assert!(!joined(0, 0));
        assert!(!joined(1, 1));
        let group = |s: usize, a: usize| match (s, a) {
            (0, 1) => Some(4),
            (1, 1) => Some(2),
            _ => None,
        };
        let groups = joined_groups(&path, &group);
        assert_eq!(groups(1, 0), Some(4));
        assert_eq!(groups(1, 1), Some(2));
        assert_eq!(groups(0, 0), None);
    }
}

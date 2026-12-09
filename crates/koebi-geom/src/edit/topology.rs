//! Edits that change a path's anchors: merging them ([`merge`]), deleting points or the
//! segments between them ([`delete_points`], [`delete_segments`]), closing or opening
//! subpaths ([`toggle_cyclic`]). Each says where every anchor went ([`Remap`]).
//!
//! - **Merging** moves each group of anchors to its target. Anchors of a group next to each
//!   other in a subpath become one, with the incoming handle of the first and the outgoing
//!   handle of the last, so that the curve either side keeps its shape. When exactly two ends
//!   of open subpaths meet in a group, they join: the two ends of one subpath close it, ends of
//!   two subpaths of one spline kind make one subpath of them.
//! - **Deleting points** keeps every subpath in one piece: its neighbours join across a deleted
//!   point. **Deleting segments** removes those whose two ends are selected, splitting the
//!   subpath there; a piece left with one point goes.
//! - **A junction's members** are merged, deleted or cut together, as one point; a junction left
//!   with one member is no more. An anchor merged into another gives it its junction: two
//!   junctions merged become one.
//! - **Toggling cyclic** changes the subpaths of the anchors selected themselves, not those of
//!   the junctions they belong to: closing a trunk leaves its branches open.

use super::junctions::{joined, joined_groups};
use crate::path::{Anchor, HandleKind, Junction, Path, Spline, Subpath};
use crate::{Point, Vector};

/// Where each anchor of a path went in an edit that adds, removes, joins or reorders anchors:
/// what the selection of points follows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Remap {
    /// Where the anchors of each subpath before start in `to`.
    starts: Vec<usize>,
    /// For each anchor before, its subpath and anchor after; `None` once it is gone.
    to: Vec<Option<(usize, usize)>>,
}

impl Remap {
    /// A remap of `path`'s anchors, every one gone until set.
    fn gone(path: &Path) -> Self {
        let mut starts = Vec::with_capacity(path.subpaths.len());
        let mut count = 0;
        for subpath in &path.subpaths {
            starts.push(count);
            count += subpath.anchors.len();
        }
        Self {
            starts,
            to: vec![None; count],
        }
    }

    /// A remap of `path`'s anchors, each staying where it is.
    pub(super) fn identity(path: &Path) -> Self {
        let mut remap = Self::gone(path);
        for (s, subpath) in path.subpaths.iter().enumerate() {
            remap.set_subpath(s, (0..subpath.anchors.len()).map(|a| Some((s, a))));
        }
        remap
    }

    /// Says where the anchors of the subpath `subpath` before went, in their order.
    pub(super) fn set_subpath(
        &mut self,
        subpath: usize,
        to: impl IntoIterator<Item = Option<(usize, usize)>>,
    ) {
        let start = self.starts[subpath];
        for (slot, to) in self.to[start..].iter_mut().zip(to) {
            *slot = to;
        }
    }

    /// The index in `to` of the anchor `anchor` of the subpath `subpath` before.
    fn slot(&self, (subpath, anchor): (usize, usize)) -> Option<usize> {
        let start = *self.starts.get(subpath)?;
        let end = self
            .starts
            .get(subpath + 1)
            .copied()
            .unwrap_or(self.to.len());
        (anchor < end - start).then_some(start + anchor)
    }

    /// Where the anchor `anchor` of the subpath `subpath` went, as subpath and anchor indices;
    /// `None` when it is gone, or was not there.
    #[must_use]
    pub fn get(&self, subpath: usize, anchor: usize) -> Option<(usize, usize)> {
        self.to[self.slot((subpath, anchor))?]
    }
}

/// A subpath being rebuilt: its anchors, each with the anchor it was before the edit and the
/// group it merges into.
#[derive(Clone, Debug, Default)]
struct Piece {
    anchors: Vec<Anchor>,
    origins: Vec<(usize, usize)>,
    groups: Vec<Option<usize>>,
    closed: bool,
    spline: Spline,
}

impl Piece {
    /// The subpath `index` of `subpath`, its anchors in the groups `group` gives.
    fn new(index: usize, subpath: Subpath, group: &dyn Fn(usize, usize) -> Option<usize>) -> Self {
        let count = subpath.anchors.len();
        Self {
            origins: (0..count).map(|a| (index, a)).collect(),
            groups: (0..count).map(|a| group(index, a)).collect(),
            anchors: subpath.anchors,
            closed: subpath.closed,
            spline: subpath.spline,
        }
    }

    /// Its anchors in the other order, each one's handles swapped.
    fn reverse(&mut self) {
        self.anchors.reverse();
        self.origins.reverse();
        self.groups.reverse();
        for anchor in &mut self.anchors {
            core::mem::swap(&mut anchor.handle_in, &mut anchor.handle_out);
        }
    }

    /// Its anchors from `start` on, around: a closed piece's first anchor moved.
    fn rotate(&mut self, start: usize) {
        self.anchors.rotate_left(start);
        self.origins.rotate_left(start);
        self.groups.rotate_left(start);
    }

    /// Takes the anchor `index` away, `absorbed` noting that it now stands at `into`.
    fn absorb(&mut self, index: usize, into: (usize, usize), absorbed: &mut Vec<Absorbed>) {
        let anchor = self.anchors.remove(index);
        absorbed.push(Absorbed {
            from: self.origins.remove(index),
            into,
            junction: anchor.junction,
        });
        self.groups.remove(index);
    }
}

/// An anchor merged into another: it went where `into` goes, its junction with it.
#[derive(Clone, Copy, Debug)]
struct Absorbed {
    from: (usize, usize),
    into: (usize, usize),
    junction: Option<Junction>,
}

/// Puts the pieces back into `path` and says where every anchor went. Pieces of no anchors
/// go.
fn finish(path: &mut Path, pieces: Vec<Piece>, absorbed: &[Absorbed], mut remap: Remap) -> Remap {
    path.subpaths.clear();
    for piece in pieces.into_iter().filter(|piece| !piece.anchors.is_empty()) {
        let index = path.subpaths.len();
        for (a, &origin) in piece.origins.iter().enumerate() {
            if let Some(slot) = remap.slot(origin) {
                remap.to[slot] = Some((index, a));
            }
        }
        path.subpaths.push(Subpath {
            closed: piece.closed && piece.anchors.len() > 1,
            anchors: piece.anchors,
            spline: piece.spline,
        });
    }
    // Last first: an anchor absorbed into one absorbed later goes where that one went.
    for merged in absorbed.iter().rev() {
        if let (Some(from), Some(into)) = (remap.slot(merged.from), remap.slot(merged.into)) {
            remap.to[from] = remap.to[into];
        }
    }
    for merged in absorbed {
        let went = remap.slot(merged.from).and_then(|from| remap.to[from]);
        if let (Some(junction), Some(at)) = (merged.junction, went) {
            give_junction(path, at, junction);
        }
    }
    path.settle();
    remap
}

/// Gives the anchor `at` (subpath and anchor index) of `path` the junction `junction`; one it
/// has already becomes that one everywhere, the two junctions meeting at one point.
fn give_junction(path: &mut Path, (s, a): (usize, usize), junction: Junction) {
    let Some(anchor) = path
        .subpaths
        .get_mut(s)
        .and_then(|subpath| subpath.anchors.get_mut(a))
    else {
        return;
    };
    match anchor.junction.replace(junction) {
        Some(other) if other != junction => {
            let anchors = path
                .subpaths
                .iter_mut()
                .flat_map(|subpath| &mut subpath.anchors);
            for anchor in anchors.filter(|anchor| anchor.junction == Some(other)) {
                anchor.junction = Some(junction);
            }
        }
        Some(_) | None => {}
    }
}

/// Merges the anchors of `path` into groups: `group` gives an anchor's group (by subpath and
/// anchor index), `None` for anchors left; each group goes to its point in `targets`, which
/// holds one per group.
///
/// Anchors of a group next to each other become one; exactly two open ends in a group close
/// their subpath or join their two subpaths, as the module says.
pub fn merge(
    path: &mut Path,
    group: &dyn Fn(usize, usize) -> Option<usize>,
    targets: &[Point],
) -> Remap {
    let group = joined_groups(path, group);
    let remap = Remap::gone(path);
    let mut absorbed = Vec::new();
    let mut pieces: Vec<Piece> = core::mem::take(&mut path.subpaths)
        .into_iter()
        .enumerate()
        .map(|(index, subpath)| Piece::new(index, subpath, &group))
        .collect();
    for piece in &mut pieces {
        for (anchor, group) in piece.anchors.iter_mut().zip(&piece.groups) {
            if let Some(target) = group.and_then(|group| targets.get(group)) {
                anchor.position = *target;
            }
        }
        collapse_runs(piece, &mut absorbed);
    }
    for group in 0..targets.len() {
        join_ends(&mut pieces, group, &mut absorbed);
    }
    finish(path, pieces, &absorbed, remap)
}

/// Makes one anchor of each run of anchors of one group next to each other in `piece`.
fn collapse_runs(piece: &mut Piece, absorbed: &mut Vec<Absorbed>) {
    let count = piece.anchors.len();
    let same = |groups: &[Option<usize>], a: usize, b: usize| {
        groups[a].is_some() && groups[a] == groups[b]
    };
    // A run across the closing segment of a closed piece is brought to its start.
    if piece.closed
        && count > 1
        && same(&piece.groups, count - 1, 0)
        && let Some(start) = (1..count).find(|&a| !same(&piece.groups, a - 1, a))
    {
        piece.rotate(start);
    }
    let mut first = 0;
    while first < piece.anchors.len() {
        let mut last = first;
        while last + 1 < piece.anchors.len() && same(&piece.groups, first, last + 1) {
            last += 1;
        }
        if last > first {
            let kind = run_kind(&piece.anchors[first..=last]);
            let handle_out = piece.anchors[last].handle_out;
            // The run stands where its earliest anchor stood, so that the others keep theirs.
            let keep = *piece.origins[first..=last]
                .iter()
                .min()
                .expect("a run has anchors");
            for _ in first..last {
                piece.absorb(first + 1, keep, absorbed);
            }
            // The run's first anchor stays, standing for `keep`: its junction stays on it.
            let first_origin = core::mem::replace(&mut piece.origins[first], keep);
            absorbed.push(Absorbed {
                from: first_origin,
                into: keep,
                junction: None,
            });
            let kept = &mut piece.anchors[first];
            kept.handle_out = handle_out;
            kept.kind = kind;
        }
        first += 1;
    }
    // A closed piece turned for a run starts again where it started.
    if piece.closed
        && let Some(start) = (0..piece.origins.len()).min_by_key(|&a| piece.origins[a])
    {
        piece.rotate(start);
    }
}

/// The kind of the anchor a run of anchors merges into: their automatic kind when they all
/// have it, else a corner, its handles coming from two anchors.
fn run_kind(run: &[Anchor]) -> HandleKind {
    match run[0].kind {
        kind if kind.is_automatic() && run.iter().all(|anchor| anchor.kind == kind) => kind,
        _ => HandleKind::Corner,
    }
}

/// An end of an open piece: the piece's index, and whether it is its last anchor.
type End = (usize, bool);

/// Closes or joins the open ends of `group`, when there are exactly two.
fn join_ends(pieces: &mut [Piece], group: usize, absorbed: &mut Vec<Absorbed>) {
    let mut ends = [None; 2];
    let mut found = 0;
    for (index, piece) in pieces.iter().enumerate() {
        if piece.closed || piece.anchors.is_empty() {
            continue;
        }
        let last = piece.anchors.len() - 1;
        // A piece of one anchor has one end, which can be either.
        let candidates = [(0, false), (last, true)];
        let count = if last == 0 { 1 } else { 2 };
        for &(anchor, at_last) in &candidates[..count] {
            if piece.groups[anchor] == Some(group) {
                if found < 2 {
                    ends[found] = Some((index, at_last));
                }
                found += 1;
            }
        }
    }
    if let (2, [Some(a), Some(b)]) = (found, ends) {
        if a.0 == b.0 {
            close(&mut pieces[a.0], absorbed);
        } else {
            join(pieces, a, b, absorbed);
        }
    }
}

/// Closes an open piece whose two ends met: its last anchor merges into its first.
fn close(piece: &mut Piece, absorbed: &mut Vec<Absorbed>) {
    let last = piece.anchors.len() - 1;
    let handle_in = piece.anchors[last].handle_in;
    let into = piece.origins[0];
    piece.absorb(last, into, absorbed);
    let first = &mut piece.anchors[0];
    first.handle_in = handle_in;
    first.kind = run_kind(&[*first]);
    piece.closed = true;
}

/// Joins the open pieces of the ends `a` and `b` into the piece of `a`: the end of `b` merges
/// into the end of `a`. Pieces of different spline kinds stay apart.
fn join(pieces: &mut [Piece], (a, a_last): End, (b, b_last): End, absorbed: &mut Vec<Absorbed>) {
    if pieces[a].spline != pieces[b].spline {
        return;
    }
    let mut taken = core::mem::take(&mut pieces[b]);
    let kept = &mut pieces[a];
    if !a_last {
        kept.reverse();
    }
    if b_last {
        taken.reverse();
    }
    let handle_out = taken.anchors[0].handle_out;
    let into = *kept.origins.last().expect("an open end is an anchor");
    taken.absorb(0, into, absorbed);
    let end = kept.anchors.last_mut().expect("an open end is an anchor");
    end.handle_out = handle_out;
    end.kind = run_kind(&[*end]);
    kept.anchors.append(&mut taken.anchors);
    kept.origins.append(&mut taken.origins);
    kept.groups.append(&mut taken.groups);
}

/// Merges the anchors `selected` that lie within `distance` of each other, through chains of
/// such neighbours, each cluster at its mean point; lone ones stay.
pub fn merge_by_distance(
    path: &mut Path,
    selected: &dyn Fn(usize, usize) -> bool,
    distance: f64,
) -> Remap {
    let selected = &joined(path, selected);
    let chosen: Vec<((usize, usize), Point)> = path
        .subpaths
        .iter()
        .enumerate()
        .flat_map(|(s, subpath)| {
            subpath
                .anchors
                .iter()
                .enumerate()
                .filter(move |&(a, _)| selected(s, a))
                .map(move |(a, anchor)| ((s, a), anchor.position))
        })
        .collect();
    // Near pairs joined, found sweeping along x: a union-find over the chosen anchors.
    let count = chosen.len();
    let mut parent: Vec<usize> = (0..count).collect();
    let mut by_x: Vec<usize> = (0..count).collect();
    by_x.sort_by(|&i, &j| chosen[i].1.x.total_cmp(&chosen[j].1.x));
    let limit = distance * distance;
    for (k, &i) in by_x.iter().enumerate() {
        for &j in &by_x[k + 1..] {
            if chosen[j].1.x - chosen[i].1.x > distance {
                break;
            }
            if chosen[i].1.distance_squared(chosen[j].1) <= limit {
                let (a, b) = (root(&mut parent, i), root(&mut parent, j));
                parent[a.max(b)] = a.min(b);
            }
        }
    }
    // Clusters of two or more, numbered in order, at their mean points.
    let roots: Vec<usize> = (0..count).map(|i| root(&mut parent, i)).collect();
    let mut members = vec![0_usize; count];
    for &r in &roots {
        members[r] += 1;
    }
    let mut cluster = vec![None; count];
    let mut sums: Vec<(Vector, usize)> = Vec::new();
    let mut numbers = vec![None; count];
    for (i, &r) in roots.iter().enumerate() {
        if members[r] < 2 {
            continue;
        }
        let number = *numbers[r].get_or_insert_with(|| {
            sums.push((Vector::ZERO, 0));
            sums.len() - 1
        });
        cluster[i] = Some(number);
        let (sum, count) = &mut sums[number];
        *sum += chosen[i].1 - Point::ORIGIN;
        *count += 1;
    }
    let targets: Vec<Point> = sums
        .iter()
        .map(|&(sum, count)| Point::ORIGIN + sum / count as f64)
        .collect();
    let group = |s: usize, a: usize| {
        chosen
            .binary_search_by(|(at, _)| at.cmp(&(s, a)))
            .ok()
            .and_then(|i| cluster[i])
    };
    merge(path, &group, &targets)
}

/// The root of `i`'s set in a union-find, the path to it halved.
fn root(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

/// Deletes the anchors `selected`: each subpath stays one piece, joined across its deleted
/// points; a subpath with none left goes, one with a single anchor left opens.
pub fn delete_points(path: &mut Path, selected: &dyn Fn(usize, usize) -> bool) -> Remap {
    let selected = joined(path, selected);
    let remap = Remap::gone(path);
    let pieces = core::mem::take(&mut path.subpaths)
        .into_iter()
        .enumerate()
        .map(|(index, subpath)| {
            let mut piece = Piece::new(index, subpath, &|_, _| None);
            let mut a = 0;
            while a < piece.anchors.len() {
                if selected(piece.origins[a].0, piece.origins[a].1) {
                    piece.anchors.remove(a);
                    piece.origins.remove(a);
                    piece.groups.remove(a);
                } else {
                    a += 1;
                }
            }
            piece
        })
        .collect();
    finish(path, pieces, &[], remap)
}

/// Deletes the segments whose two ends are `selected`, splitting their subpaths there: a closed
/// subpath opens, an open one breaks in two. Pieces left with one anchor go.
pub fn delete_segments(path: &mut Path, selected: &dyn Fn(usize, usize) -> bool) -> Remap {
    let selected = joined(path, selected);
    let remap = Remap::gone(path);
    let mut pieces = Vec::new();
    for (index, subpath) in core::mem::take(&mut path.subpaths).into_iter().enumerate() {
        let mut piece = Piece::new(index, subpath, &|_, _| None);
        let count = piece.anchors.len();
        let segments = if piece.closed {
            count
        } else {
            count.saturating_sub(1)
        };
        // Whether the segment from the anchor `a` to the next goes.
        let cut = |a: usize| selected(index, a) && selected(index, (a + 1) % count);
        let Some(first_cut) = (0..segments).find(|&a| cut(a)) else {
            pieces.push(piece);
            continue;
        };
        if piece.closed {
            // Open across the first cut: it becomes the gap between the ends.
            piece.rotate(first_cut + 1);
            piece.closed = false;
        }
        let mut start = 0;
        for (a, &(_, original)) in piece.origins.iter().enumerate() {
            if a + 1 == count || cut(original) {
                if a > start {
                    pieces.push(Piece {
                        anchors: piece.anchors[start..=a].to_vec(),
                        origins: piece.origins[start..=a].to_vec(),
                        groups: piece.groups[start..=a].to_vec(),
                        closed: false,
                        spline: piece.spline,
                    });
                }
                start = a + 1;
            }
        }
    }
    finish(path, pieces, &[], remap)
}

/// Closes the open subpaths with an anchor `selected` and opens the closed ones; subpaths of
/// one anchor stay as they are. The anchors stay where they are in their subpaths.
pub fn toggle_cyclic(path: &mut Path, selected: &dyn Fn(usize, usize) -> bool) {
    for (s, subpath) in path.subpaths.iter_mut().enumerate() {
        if subpath.anchors.len() > 1 && (0..subpath.anchors.len()).any(|a| selected(s, a)) {
            subpath.closed = !subpath.closed;
            subpath.settle_handles();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An open Bézier subpath of corners along x, 10 apart, numbered from 0.
    fn line(count: usize, y: f64) -> Subpath {
        Subpath {
            anchors: (0..count)
                .map(|i| Anchor::corner(Point::new(i as f64 * 10.0, y)))
                .collect(),
            closed: false,
            spline: Spline::Bezier,
        }
    }

    fn xs(subpath: &Subpath) -> Vec<f64> {
        subpath
            .anchors
            .iter()
            .map(|anchor| anchor.position.x)
            .collect()
    }

    #[test]
    fn neighbours_of_a_group_become_one_keeping_the_outer_handles() {
        let mut path = Path {
            subpaths: vec![line(5, 0.0)],
        };
        let anchors = &mut path.subpaths[0].anchors;
        anchors[1].handle_in = Some(Vector::new(-1.0, 0.0));
        anchors[3].handle_out = Some(Vector::new(2.0, 0.0));
        let group = |_: usize, a: usize| (1..=3).contains(&a).then_some(0);
        let remap = merge(&mut path, &group, &[Point::new(20.0, 5.0)]);
        let subpath = &path.subpaths[0];
        assert_eq!(subpath.anchors.len(), 3);
        let merged = subpath.anchors[1];
        assert_eq!(merged.position, Point::new(20.0, 5.0));
        assert_eq!(merged.handle_in, Some(Vector::new(-1.0, 0.0)));
        assert_eq!(merged.handle_out, Some(Vector::new(2.0, 0.0)));
        assert_eq!(merged.kind, HandleKind::Corner);
        // Every merged anchor went to the one point; the others moved down.
        for a in 1..=3 {
            assert_eq!(remap.get(0, a), Some((0, 1)));
        }
        assert_eq!(remap.get(0, 4), Some((0, 2)));
        assert_eq!(remap.get(0, 5), None);
        assert_eq!(remap.get(1, 0), None);
    }

    #[test]
    fn anchors_apart_meet_without_merging_and_runs_wrap_around_closed_subpaths() {
        // Anchors 0 and 2 of an open line: both at the target, still two.
        let mut path = Path {
            subpaths: vec![line(4, 0.0)],
        };
        let at = Point::new(0.0, 9.0);
        merge(&mut path, &|_, a| (a == 1 || a == 3).then_some(0), &[at]);
        assert_eq!(path.subpaths[0].anchors.len(), 4);
        assert_eq!(path.subpaths[0].anchors[3].position, at);
        // The last and first anchors of a closed subpath are neighbours.
        let mut closed = line(4, 0.0);
        closed.closed = true;
        let mut path = Path {
            subpaths: vec![closed],
        };
        let remap = merge(&mut path, &|_, a| (a == 0 || a == 3).then_some(0), &[at]);
        let subpath = &path.subpaths[0];
        assert!(subpath.closed);
        assert_eq!(subpath.anchors.len(), 3);
        assert_eq!(remap.get(0, 0), remap.get(0, 3));
        // It stands where the first stood; the others keep their places.
        assert_eq!(remap.get(0, 0), Some((0, 0)));
        assert_eq!(subpath.anchors[0].position, at);
        assert_eq!(remap.get(0, 1), Some((0, 1)));
        assert_eq!(remap.get(0, 2), Some((0, 2)));
    }

    #[test]
    fn two_ends_close_their_subpath_or_join_two_into_one() {
        // Both ends of one line: it closes.
        let mut path = Path {
            subpaths: vec![line(4, 0.0)],
        };
        let remap = merge(
            &mut path,
            &|_, a| (a == 0 || a == 3).then_some(0),
            &[Point::new(0.0, 0.0)],
        );
        let subpath = &path.subpaths[0];
        assert!(subpath.closed);
        assert_eq!(xs(subpath), [0.0, 10.0, 20.0]);
        assert_eq!(remap.get(0, 3), Some((0, 0)));
        // The first ends of two lines: one subpath through the joint, the first reversed.
        let mut path = Path {
            subpaths: vec![line(3, 0.0), line(3, 10.0)],
        };
        path.subpaths[1].anchors[0].handle_out = Some(Vector::new(1.0, 1.0));
        let remap = merge(
            &mut path,
            &|_, a| (a == 0).then_some(0),
            &[Point::new(0.0, 5.0)],
        );
        assert_eq!(path.subpaths.len(), 1);
        let joined = &path.subpaths[0];
        assert!(!joined.closed);
        assert_eq!(xs(joined), [20.0, 10.0, 0.0, 10.0, 20.0]);
        assert_eq!(joined.anchors[2].handle_out, Some(Vector::new(1.0, 1.0)));
        assert_eq!(remap.get(0, 0), Some((0, 2)));
        assert_eq!(remap.get(1, 0), Some((0, 2)));
        assert_eq!(remap.get(1, 2), Some((0, 4)));
        assert_eq!(remap.get(0, 2), Some((0, 0)));
        // Three ends in a group, or ends of different splines: they meet, nothing joins.
        let mut path = Path {
            subpaths: vec![line(2, 0.0), line(2, 10.0), line(2, 20.0)],
        };
        merge(&mut path, &|_, a| (a == 0).then_some(0), &[Point::ORIGIN]);
        assert_eq!(path.subpaths.len(), 3);
        let mut poly = line(2, 10.0);
        poly.spline = Spline::Poly;
        let mut path = Path {
            subpaths: vec![line(2, 0.0), poly],
        };
        merge(&mut path, &|_, a| (a == 0).then_some(0), &[Point::ORIGIN]);
        assert_eq!(path.subpaths.len(), 2);
    }

    #[test]
    fn merging_by_distance_fuses_chains_of_near_anchors_at_their_mean() {
        let mut path = Path {
            subpaths: vec![line(2, 0.0), line(2, 0.5)],
        };
        // The second line runs half a unit below the first: their ends fuse, joining them at
        // one end and closing the loop at the other.
        let remap = merge_by_distance(&mut path, &|_, _| true, 1.0);
        assert_eq!(path.subpaths.len(), 1);
        let loop_ = &path.subpaths[0];
        assert!(loop_.closed);
        let points: Vec<Point> = loop_.anchors.iter().map(|anchor| anchor.position).collect();
        assert_eq!(points, [Point::new(10.0, 0.25), Point::new(0.0, 0.25)]);
        assert_eq!(remap.get(1, 1), remap.get(0, 1));
        assert_eq!(remap.get(1, 0), remap.get(0, 0));
        // Too far apart, or not selected: they stay.
        let mut path = Path {
            subpaths: vec![line(3, 0.0)],
        };
        let was = path.clone();
        merge_by_distance(&mut path, &|_, _| true, 5.0);
        assert_eq!(path, was);
    }

    #[test]
    fn deleted_points_leave_their_subpath_whole_and_deleted_segments_split_it() {
        let mut path = Path {
            subpaths: vec![line(4, 0.0), line(1, 10.0)],
        };
        let remap = delete_points(&mut path, &|s, a| (s, a) == (0, 1) || s == 1);
        assert_eq!(path.subpaths.len(), 1);
        assert_eq!(xs(&path.subpaths[0]), [0.0, 20.0, 30.0]);
        assert_eq!((remap.get(0, 1), remap.get(0, 2)), (None, Some((0, 1))));
        assert_eq!(remap.get(1, 0), None);
        // The segment from 1 to 2 of an open line: two pieces.
        let mut path = Path {
            subpaths: vec![line(4, 0.0)],
        };
        let remap = delete_segments(&mut path, &|_, a| a == 1 || a == 2);
        assert_eq!(path.subpaths.len(), 2);
        assert_eq!(xs(&path.subpaths[0]), [0.0, 10.0]);
        assert_eq!(xs(&path.subpaths[1]), [20.0, 30.0]);
        assert_eq!(remap.get(0, 2), Some((1, 0)));
        // A closed subpath opens across its cut; pieces of one point go.
        let mut closed = line(4, 0.0);
        closed.closed = true;
        let mut path = Path {
            subpaths: vec![closed],
        };
        let remap = delete_segments(&mut path, &|_, a| a != 1);
        assert_eq!(path.subpaths.len(), 1);
        let opened = &path.subpaths[0];
        assert!(!opened.closed);
        assert_eq!(xs(opened), [0.0, 10.0, 20.0]);
        assert_eq!((remap.get(0, 3), remap.get(0, 1)), (None, Some((0, 1))));
    }

    #[test]
    fn cyclic_toggles_the_subpaths_of_the_selection() {
        let mut path = Path {
            subpaths: vec![line(3, 0.0), line(3, 10.0), line(1, 20.0)],
        };
        toggle_cyclic(&mut path, &|s, a| (s == 0 && a == 2) || s == 2);
        let closed: Vec<bool> = path.subpaths.iter().map(|s| s.closed).collect();
        assert_eq!(closed, [true, false, false]);
        toggle_cyclic(&mut path, &|s, _| s == 0);
        assert!(!path.subpaths[0].closed);
    }
}

//! Where a repeat's objects lie along a line.
//!
//! - **Without anchors**, its groups follow its distribution from the start of the line it is
//!   not trimmed of: the first one there when it is trimmed, else in the middle of its cell.
//! - **With anchors** ([`RepeatAnchor`], the marks that ask), a group is centered on each, or
//!   the space between two. From one anchor to the next the pitch stretches for a whole number
//!   of groups to fit; beyond the outer ones it runs as it is, to the ends. Along a closed line
//!   without trims, the anchors go round: the last one is fitted to the first, a lap further.
//! - **An anchor stays centered** whatever its neighbours ask: the space about it is as wide as
//!   the groups beside it are apart, the closer ones when its two sides differ. Where two
//!   anchors leave no room for a group of each between them, they share one.

use core::ops::Range;

use super::{Distribute, StrokeRepeat, TrimMeasure};

/// The most groups a repeat lays out along one line: past it, the pitch is a mistake.
const MOST: usize = 100_000;

/// The most objects a stroke's repeat lays out along one line, its groups' together: past it,
/// a group's count is a mistake.
pub(super) const MOST_OBJECTS: usize = 1_000_000;

/// How close two places along a line are one.
const SAME: f64 = 1e-9;

/// A point of the line a repeat's groups are centered about.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct RepeatAnchor {
    /// Where on it, in arc length.
    pub(super) at: f64,
    /// Whether the space between two groups is centered there, rather than a group.
    pub(super) between: bool,
    /// The pitch of the groups after it; the repeat's own without.
    pub(super) pitch: Option<f64>,
}

impl RepeatAnchor {
    /// `anchors` of a line of `length`, `closed` or not, in order along it: the first told
    /// where several are at one place.
    pub(super) fn in_order(
        anchors: impl Iterator<Item = Self>,
        (length, closed): (f64, bool),
    ) -> Vec<Self> {
        let mut anchors: Vec<_> = anchors.collect();
        anchors.sort_by(|a, b| a.at.total_cmp(&b.at));
        anchors.dedup_by(|a, b| a.at - b.at < SAME);
        // The end of a closed line is its start.
        if closed
            && let [first, .., last] = anchors.as_slice()
            && first.at + length - last.at < SAME
        {
            anchors.pop();
        }
        anchors
    }

    /// The pitch after it on a run of `pitch`.
    fn pitch(self, pitch: f64) -> f64 {
        match self.pitch {
            Some(own) if own > 0.0 && own.is_finite() => own,
            _ => pitch,
        }
    }
}

/// The distance between the centers of the groups of `repeat`, whose object reaches `half`
/// either way along the line; `None` when the line's length sets it. Infinite for one that
/// leaves no second group.
pub(super) fn pitch(repeat: &StrokeRepeat, half: f64) -> Option<f64> {
    let pitch = match repeat.distribute {
        Distribute::Pitch(pitch) => pitch.abs(),
        Distribute::Gap(gap) => gap.abs() + 2.0 * reach(repeat, half),
        Distribute::Density(per_hundred) => 100.0 / per_hundred.abs(),
        Distribute::Count(_) => return None,
    };
    Some(if pitch > 0.0 { pitch } else { f64::INFINITY })
}

/// The length between the centers of the first and the last object of a group of `repeat`.
fn span(repeat: &StrokeRepeat) -> f64 {
    #[allow(clippy::cast_precision_loss, reason = "a small count of objects")]
    let steps = (repeat.group_count.max(1) - 1) as f64;
    steps * repeat.group_pitch.abs()
}

/// How far a group of `repeat` reaches either way of its center, its object `half`.
fn reach(repeat: &StrokeRepeat, half: f64) -> f64 {
    span(repeat) * 0.5 + half
}

/// The arc lengths of a repeat's object centers on a line of `length`, `closed` or not, whose
/// object reaches `half` either way along it, its groups pinned to `anchors`, in order along
/// the line ([`RepeatAnchor::in_order`]): `limit` at most, the first ones. The objects of a
/// group past an end of an open line are left out.
pub(super) fn positions(
    repeat: &StrokeRepeat,
    (length, closed): (f64, bool),
    half: f64,
    anchors: &[RepeatAnchor],
    limit: usize,
) -> Vec<f64> {
    let measure = if repeat.trim_measure == TrimMeasure::Outside {
        reach(repeat, half)
    } else {
        0.0
    };
    let (start, end) = (
        repeat.trims[0].max(0.0) + measure,
        length - repeat.trims[1].max(0.0) - measure,
    );
    // Round a whole closed line, anchors leave no end to keep from.
    let round = closed && !anchors.is_empty() && repeat.trims.iter().all(|trim| *trim <= 0.0);
    let lap = (round && length > 0.0 && length.is_finite()).then_some(length);
    if lap.is_none() && (end < start || !end.is_finite()) {
        return Vec::new();
    }
    let pitch = pitch(repeat, half).unwrap_or_else(|| {
        let Distribute::Count(groups) = repeat.distribute else {
            return f64::INFINITY;
        };
        #[allow(clippy::cast_precision_loss, reason = "a count of groups")]
        let groups = groups.max(1) as f64;
        // A space after each of them round a lap, between them along a line.
        lap.map_or_else(
            || {
                if groups > 1.0 {
                    (end - start) / (groups - 1.0)
                } else {
                    f64::INFINITY
                }
            },
            |lap| lap / groups,
        )
    });
    let mut centers = Vec::new();
    if !anchors.is_empty() {
        anchored(anchors, pitch, (start, end), lap, &mut centers);
    } else if pitch.is_finite() {
        // Pinned to the start when trimmed there, else centered in its first cell.
        let pinned = repeat.trims[0] > 0.0 || matches!(repeat.distribute, Distribute::Count(_));
        let first = if pinned { 0.0 } else { pitch * 0.5 };
        let at = start + (first + repeat.phase).rem_euclid(pitch);
        run(at, pitch, end, &mut centers);
    } else {
        centers.push(f64::midpoint(start, end));
    }
    // Each group's objects about its center, as many as the limit leaves.
    let count = repeat.group_count.clamp(1, limit.max(1));
    let pitch = repeat.group_pitch.abs();
    #[allow(clippy::cast_precision_loss, reason = "a count of objects")]
    let span = (count - 1) as f64 * pitch;
    let mut all = Vec::with_capacity(centers.len().saturating_mul(count).min(limit));
    'all: for center in centers {
        let first = center - span * 0.5;
        for k in kept(first, pitch, count, (length, closed)) {
            if all.len() >= limit {
                break 'all;
            }
            #[allow(clippy::cast_precision_loss, reason = "a small index")]
            all.push(first + k as f64 * pitch);
        }
    }
    all
}

/// The objects of a group, `count` of them `pitch` apart from `first`, that lie on a line of
/// `length`, `closed` or not: all of them round a closed line, those within its ends on an open
/// one, found without trying the others.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "whole numbers between 0 and a count of objects"
)]
fn kept(first: f64, pitch: f64, count: usize, (length, closed): (f64, bool)) -> Range<usize> {
    if closed {
        return 0..count;
    }
    if pitch <= 0.0 || !pitch.is_finite() {
        // All at one place.
        return if (-SAME..=length + SAME).contains(&first) {
            0..count
        } else {
            0..0
        };
    }
    let last = count.saturating_sub(1) as f64;
    let low = ((-SAME - first) / pitch).ceil().clamp(0.0, last + 1.0);
    let high = ((length + SAME - first) / pitch).floor().clamp(-1.0, last);
    if high < low {
        return 0..0;
    }
    low as usize..high as usize + 1
}

/// The arc lengths of `repeat`'s object centers along a line of `length`, `closed` or not, its
/// object reaching `half` either way along it, `limit` at most: as a repeat lays them out where
/// no mark pins its groups, or, `from` given, as one pinning a group there does; round a closed
/// line it is not trimmed of, its groups then go round it whole, the pitch fitted to the lap.
/// An Along Path spreads its copies so ([`crate::kinds::along_path`]).
pub(crate) fn repeat_positions(
    repeat: &StrokeRepeat,
    line: (f64, bool),
    half: f64,
    from: Option<f64>,
    limit: usize,
) -> Vec<f64> {
    let anchor = from.map(|at| RepeatAnchor {
        at,
        between: false,
        pitch: None,
    });
    positions(repeat, line, half, anchor.as_slice(), limit)
}

/// Adds to `centers` those from `at` to `end`, `pitch` apart.
fn run(mut at: f64, pitch: f64, end: f64, centers: &mut Vec<f64>) {
    while pitch.is_finite() && at <= end + SAME && centers.len() < MOST {
        centers.push(at);
        at += pitch;
    }
}

/// Adds to `centers` those between `from` and `to`, neither of them, about `pitch` apart: as
/// many as make whole steps.
fn fit(from: f64, to: f64, pitch: f64, centers: &mut Vec<f64>) {
    let room = to - from;
    let steps = (room / pitch).round();
    if steps < 2.0 {
        return;
    }
    let step = room / steps.min(1e6);
    run(from + step, step, to - step * 0.5, centers);
}

/// The stretches from each of `anchors` to the next, round a whole closed line `lap` long when
/// it is one: the places of both among them, and how far apart they are.
fn stretches(
    anchors: &[RepeatAnchor],
    lap: Option<f64>,
) -> impl Iterator<Item = ([usize; 2], f64)> + '_ {
    let along = anchors.windows(2).enumerate().filter_map(|(index, pair)| {
        let [from, to] = pair else { return None };
        Some(([index, index + 1], to.at - from.at))
    });
    let round = lap
        .zip(anchors.first().zip(anchors.last()))
        .map(|(lap, (first, last))| ([anchors.len() - 1, 0], first.at + lap - last.at));
    along.chain(round)
}

/// Half the space each of `anchors` centers between two groups of a run of `pitch`, none for
/// those a group is centered on.
fn halves(anchors: &[RepeatAnchor], pitch: f64, lap: Option<f64>) -> Vec<f64> {
    /// What the stretches beside an anchor leave it.
    #[derive(Clone, Copy)]
    struct Room {
        /// Half the closest steps beside it.
        half: f64,
        /// The most that half is, for the anchor beyond to stay centered too.
        most: f64,
        /// Whether it shares a group with another: its space reaches that one.
        shares: bool,
    }
    let free = Room {
        half: f64::INFINITY,
        most: f64::INFINITY,
        shares: false,
    };
    let mut rooms = vec![free; anchors.len()];
    for (ends, length) in stretches(anchors, lap) {
        let between = ends.map(|end| anchors.get(end).is_some_and(|anchor| anchor.between));
        // Half spaces at its two ends: with one, the steps are a whole number and a half.
        let spaces = f64::from(u8::from(between[0]) + u8::from(between[1]));
        if spaces == 0.0 {
            continue;
        }
        let own = anchors.get(ends[0]).map_or(pitch, |from| from.pitch(pitch));
        let whole = (spaces * 0.5).floor();
        let part = spaces * 0.5 - whole;
        let steps = (length / own - part).round().max(whole) + part;
        for (end, _) in ends.iter().zip(between).filter(|(_, between)| *between) {
            if let Some(room) = rooms.get_mut(*end) {
                room.half = room.half.min(0.5 * length / steps);
                room.most = room.most.min(length / spaces);
                room.shares |= 2.0 * steps <= spaces;
            }
        }
    }
    anchors
        .iter()
        .zip(rooms)
        .map(|(anchor, room)| match room {
            _ if !anchor.between => 0.0,
            Room { shares: true, .. } => room.most,
            // Between two ends of the line, nothing stretches its pitch.
            _ if room.half.is_infinite() => anchor.pitch(pitch) * 0.5,
            _ => room.half,
        })
        .collect()
}

/// Adds to `centers` those of a run of `pitch` pinned to `anchors`, in order, from `start` to
/// `end`; or round a whole closed line, `lap` long, from the last one to the first.
fn anchored(
    anchors: &[RepeatAnchor],
    pitch: f64,
    (start, end): (f64, f64),
    lap: Option<f64>,
    centers: &mut Vec<f64>,
) {
    let halves = halves(anchors, pitch, lap);
    let half = |index: usize| halves.get(index).copied().unwrap_or(0.0);
    for (anchor, half) in anchors.iter().zip(&halves) {
        centers.extend([anchor.at - half, anchor.at + half]);
    }
    for ([from, to], length) in stretches(anchors, lap) {
        if let Some(anchor) = anchors.get(from) {
            let (after, before) = (anchor.at + half(from), anchor.at + length - half(to));
            fit(after, before, anchor.pitch(pitch), centers);
        }
    }
    if let Some(lap) = lap {
        for center in &mut *centers {
            *center = center.rem_euclid(lap);
        }
    } else if let (Some(first), Some(last)) = (anchors.first(), anchors.last()) {
        let own = last.pitch(pitch);
        run(last.at + half(anchors.len() - 1) + own, own, end, centers);
        // Backward from the first, mirrored.
        let from = centers.len();
        run(half(0) - first.at + pitch, pitch, -start, centers);
        for center in centers.iter_mut().skip(from) {
            *center = -*center;
        }
    }
    // In order along the line, each place once.
    let (start, end) = lap.map_or((start, end), |lap| (0.0, lap));
    centers.retain(|center| (start - SAME..=end + SAME).contains(center));
    centers.sort_unstable_by(f64::total_cmp);
    centers.dedup_by(|a, b| *a - *b < SAME);
    if let (Some(lap), [first, .., last]) = (lap, centers.as_slice())
        && first + lap - last < SAME
    {
        centers.pop();
    }
}

#[cfg(test)]
mod tests;

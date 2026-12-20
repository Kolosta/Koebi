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

use super::{Distribute, StrokeRepeat, TrimMeasure};

/// The most groups a repeat lays out along one line: past it, the pitch is a mistake.
const MOST: usize = 100_000;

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
/// the line ([`RepeatAnchor::in_order`]). The objects of a group past an end of an open line
/// are left out.
pub(super) fn positions(
    repeat: &StrokeRepeat,
    (length, closed): (f64, bool),
    half: f64,
    anchors: &[RepeatAnchor],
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
    // Each group's objects about its center.
    let count = repeat.group_count.max(1);
    let span = span(repeat);
    let mut all = Vec::with_capacity(centers.len() * count);
    for center in centers {
        for k in 0..count {
            #[allow(clippy::cast_precision_loss, reason = "a small index")]
            let shift = k as f64 * repeat.group_pitch.abs() - span * 0.5;
            let at = center + shift;
            if closed || (-SAME..=length + SAME).contains(&at) {
                all.push(at);
            }
        }
    }
    all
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
mod tests {
    use super::*;

    const OPEN: bool = false;
    const CLOSED: bool = true;

    /// A run laid out by `distribute`.
    fn repeat(distribute: Distribute) -> StrokeRepeat {
        StrokeRepeat {
            distribute,
            ..StrokeRepeat::default()
        }
    }

    /// A group centered at `at`.
    const fn group(at: f64) -> RepeatAnchor {
        RepeatAnchor {
            at,
            between: false,
            pitch: None,
        }
    }

    /// The space between two groups centered at `at`.
    const fn between(at: f64) -> RepeatAnchor {
        RepeatAnchor {
            between: true,
            ..group(at)
        }
    }

    #[track_caller]
    fn assert_near(got: &[f64], expected: &[f64]) {
        assert!(
            got.len() == expected.len()
                && got
                    .iter()
                    .zip(expected)
                    .all(|(got, expected)| (got - expected).abs() < 1e-9),
            "{got:?} != {expected:?}"
        );
    }

    #[test]
    fn a_repeat_lays_its_groups_out_by_pitch_count_and_gap() {
        // Every 8 along 40, centered in their cells: 4, 12, 20, 28, 36.
        let at = positions(&repeat(Distribute::Pitch(8.0)), (40.0, OPEN), 1.0, &[]);
        assert_eq!(at, [4.0, 12.0, 20.0, 28.0, 36.0]);
        // Five over the line, its ends included.
        let at = positions(&repeat(Distribute::Count(5)), (40.0, OPEN), 1.0, &[]);
        assert_eq!(at, [0.0, 10.0, 20.0, 30.0, 40.0]);
        // A gap of 2 between objects reaching 1 either way: a pitch of 4.
        let at = positions(&repeat(Distribute::Gap(2.0)), (16.0, OPEN), 1.0, &[]);
        assert_eq!(at, [2.0, 6.0, 10.0, 14.0]);
        // Alone: in the middle.
        let at = positions(&repeat(Distribute::Count(1)), (16.0, OPEN), 1.0, &[]);
        assert_eq!(at, [8.0]);
        // Groups of three 2 apart, trimmed 5 at the start, measured to their outer edge.
        let grouped = StrokeRepeat {
            group_count: 3,
            group_pitch: 2.0,
            trims: [5.0, 0.0],
            trim_measure: TrimMeasure::Outside,
            ..repeat(Distribute::Pitch(20.0))
        };
        let at = positions(&grouped, (60.0, OPEN), 1.0, &[]);
        // The first group's outer edge at 5: its center at 5 + 2 + 1 = 8.
        assert_eq!(&at[..3], [6.0, 8.0, 10.0]);
    }

    #[test]
    fn anchors_center_a_group_or_the_space_between_two() {
        let run = repeat(Distribute::Pitch(10.0));
        // Beyond a single anchor the pitch runs as it is, both ways, to the ends.
        let at = positions(&run, (40.0, OPEN), 1.0, &[group(13.0)]);
        assert_near(&at, &[3.0, 13.0, 23.0, 33.0]);
        let at = positions(&run, (40.0, OPEN), 1.0, &[between(20.0)]);
        assert_near(&at, &[5.0, 15.0, 25.0, 35.0]);
        // Between two, it stretches for whole steps: 4 of 8.75 rather than 3.5 of 10.
        let at = positions(&run, (60.0, OPEN), 1.0, &[group(10.0), group(45.0)]);
        assert_near(&at, &[0.0, 10.0, 18.75, 27.5, 36.25, 45.0, 55.0]);
        // From the group after one space to the one before the next: 15 to 45 in 3 steps.
        let at = positions(&run, (60.0, OPEN), 1.0, &[between(10.0), between(50.0)]);
        assert_near(&at, &[5.0, 15.0, 25.0, 35.0, 45.0, 55.0]);
        // Two groups where one fits: each asks for its own.
        let at = positions(&run, (20.0, OPEN), 1.0, &[group(8.0), group(12.0)]);
        assert_near(&at, &[8.0, 12.0]);
    }

    #[test]
    fn anchors_too_close_for_a_group_each_share_one_and_stay_centered() {
        let run = repeat(Distribute::Pitch(10.0));
        let open = |anchors: &[RepeatAnchor]| positions(&run, (60.0, OPEN), 1.0, anchors);
        // Half a unit more than the pitch: the space about each is half the way, not two groups
        // half a unit apart.
        assert_near(
            &open(&[between(20.0), between(30.5)]),
            &[4.75, 14.75, 25.25, 35.75, 45.75, 55.75],
        );
        assert_near(
            &open(&[between(20.0), between(24.0)]),
            &[8.0, 18.0, 22.0, 26.0, 36.0, 46.0, 56.0],
        );
        // The group another anchor is centered on bounds the space.
        assert_near(
            &open(&[between(20.0), group(27.0)]),
            &[3.0, 13.0, 27.0, 37.0, 47.0, 57.0],
        );
        // Three that cannot all share: each still stands in the middle of its space.
        assert_near(
            &open(&[between(20.0), between(24.0), between(25.0)]),
            &[8.0, 18.0, 22.0, 23.5, 24.5, 25.5, 35.5, 45.5, 55.5],
        );
        // Alone on a lap shorter than two steps: one group, opposite.
        for lap in [8.0, 12.0] {
            let at = positions(&run, (lap, CLOSED), 1.0, &[between(0.0)]);
            assert_near(&at, &[lap * 0.5]);
        }
    }

    #[test]
    fn the_space_about_an_anchor_is_the_steps_beside_it() {
        let run = repeat(Distribute::Pitch(10.0));
        // 5 steps of 9 round a lap of 45, not one of 10 and the others of 8.75.
        let at = positions(&run, (45.0, CLOSED), 1.0, &[between(0.0)]);
        assert_near(&at, &[4.5, 13.5, 22.5, 31.5, 40.5]);
        // Between two others, as the closer side: 2 steps and a half of 8, then 26 in 3 steps.
        let anchors = [group(0.0), between(20.0), group(50.0)];
        let at = positions(&run, (50.0, OPEN), 1.0, &anchors);
        let far = 26.0 / 3.0;
        assert_near(&at, &[0.0, 8.0, 16.0, 24.0, 24.0 + far, 50.0 - far, 50.0]);
    }

    #[test]
    fn anchors_come_in_order_one_at_a_place() {
        let order = |anchors: &[RepeatAnchor], closed| {
            let anchors = anchors.iter().copied();
            RepeatAnchor::in_order(anchors, (40.0, closed))
        };
        assert_eq!(
            order(&[group(9.0), between(3.0)], OPEN),
            [between(3.0), group(9.0)]
        );
        assert_eq!(order(&[between(8.0), group(8.0)], OPEN), [between(8.0)]);
        // The end of a closed line is its start, not that of an open one.
        let ends = [group(0.0), between(40.0)];
        assert_eq!(order(&ends, OPEN), ends);
        assert_eq!(order(&ends, CLOSED), [group(0.0)]);
    }

    #[test]
    fn an_anchor_s_pitch_lays_out_what_follows_it() {
        let run = repeat(Distribute::Pitch(10.0));
        let denser = |anchor: RepeatAnchor| RepeatAnchor {
            pitch: Some(5.0),
            ..anchor
        };
        // Up to the next anchor, whose groups follow the run's pitch again.
        let at = positions(&run, (50.0, OPEN), 1.0, &[denser(group(10.0)), group(30.0)]);
        assert_near(&at, &[0.0, 10.0, 15.0, 20.0, 25.0, 30.0, 40.0, 50.0]);
        // The space centered on one is as wide as its pitch; the run's comes before it.
        let at = positions(&run, (40.0, OPEN), 1.0, &[denser(between(20.0))]);
        assert_near(&at, &[7.5, 17.5, 22.5, 27.5, 32.5, 37.5]);
        // One that is no length leaves the run's.
        for pitch in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let odd = RepeatAnchor {
                pitch: Some(pitch),
                ..group(20.0)
            };
            let at = positions(&run, (40.0, OPEN), 1.0, &[odd]);
            assert_near(&at, &[0.0, 10.0, 20.0, 30.0, 40.0]);
        }
    }

    #[test]
    fn anchors_on_a_closed_line_go_round_unless_it_is_trimmed() {
        let run = repeat(Distribute::Pitch(10.0));
        // One anchor on a lap of 44: 4 steps of 11, round the start.
        let at = positions(&run, (44.0, CLOSED), 1.0, &[group(12.0)]);
        assert_near(&at, &[1.0, 12.0, 23.0, 34.0]);
        // The space between two centered on the start: half a step either side of it.
        let at = positions(&run, (40.0, CLOSED), 1.0, &[between(0.0)]);
        assert_near(&at, &[5.0, 15.0, 25.0, 35.0]);
        // Measured to the groups' outer edges, it has no edge to keep from.
        let outside = StrokeRepeat {
            trim_measure: TrimMeasure::Outside,
            ..run.clone()
        };
        let at = positions(&outside, (44.0, CLOSED), 3.0, &[group(12.0)]);
        assert_near(&at, &[1.0, 12.0, 23.0, 34.0]);
        let at = positions(&outside, (10.0, CLOSED), 6.0, &[group(5.0)]);
        assert_near(&at, &[5.0]);
        // The groups about its start stand once.
        let anchors = [between(1.8), between(10.2)];
        let at = positions(
            &repeat(Distribute::Pitch(3.6)),
            (12.0, CLOSED),
            1.0,
            &anchors,
        );
        assert_near(&at, &[0.0, 3.6, 8.4]);
        // Trimmed, it has two ends: the pitch runs as it is.
        let trimmed = StrokeRepeat {
            trims: [5.0, 0.0],
            ..run
        };
        let at = positions(&trimmed, (44.0, CLOSED), 1.0, &[group(12.0)]);
        assert_near(&at, &[12.0, 22.0, 32.0, 42.0]);
    }

    #[test]
    fn a_count_goes_round_a_closed_line_whole() {
        // One space after each, the last back to the first.
        let anchored = |groups, at| {
            let counted = repeat(Distribute::Count(groups));
            positions(&counted, (40.0, CLOSED), 1.0, &[at])
        };
        assert_near(&anchored(5, group(0.0)), &[0.0, 8.0, 16.0, 24.0, 32.0]);
        assert_near(&anchored(2, group(0.0)), &[0.0, 20.0]);
        assert_near(&anchored(1, group(4.0)), &[4.0]);
        assert_near(&anchored(1, between(4.0)), &[24.0]);
        assert_near(&anchored(4, between(0.0)), &[5.0, 15.0, 25.0, 35.0]);
    }

    #[test]
    fn a_run_without_a_pitch_keeps_its_anchors_alone() {
        for distribute in [Distribute::Count(1), Distribute::Pitch(0.0)] {
            let anchors = [group(10.0), between(20.0), group(30.0)];
            for closed in [OPEN, CLOSED] {
                let at = positions(&repeat(distribute), (40.0, closed), 1.0, &anchors);
                assert_near(&at, &[10.0, 30.0]);
            }
        }
        // A pitch that would draw without end stops.
        let dust = repeat(Distribute::Pitch(1e-9));
        for anchors in [&[][..], &[group(10.0), group(30.0)][..]] {
            assert!(positions(&dust, (40.0, OPEN), 1.0, anchors).len() <= MOST + 2);
        }
    }
}

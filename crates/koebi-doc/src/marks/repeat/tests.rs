//! Where a repeat's objects lie along a line: by its distribution, about anchors, round
//! closed lines, within limits.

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
    let at = positions(
        &repeat(Distribute::Pitch(8.0)),
        (40.0, OPEN),
        1.0,
        &[],
        MOST_OBJECTS,
    );
    assert_eq!(at, [4.0, 12.0, 20.0, 28.0, 36.0]);
    // Five over the line, its ends included.
    let at = positions(
        &repeat(Distribute::Count(5)),
        (40.0, OPEN),
        1.0,
        &[],
        MOST_OBJECTS,
    );
    assert_eq!(at, [0.0, 10.0, 20.0, 30.0, 40.0]);
    // A gap of 2 between objects reaching 1 either way: a pitch of 4.
    let at = positions(
        &repeat(Distribute::Gap(2.0)),
        (16.0, OPEN),
        1.0,
        &[],
        MOST_OBJECTS,
    );
    assert_eq!(at, [2.0, 6.0, 10.0, 14.0]);
    // Alone: in the middle.
    let at = positions(
        &repeat(Distribute::Count(1)),
        (16.0, OPEN),
        1.0,
        &[],
        MOST_OBJECTS,
    );
    assert_eq!(at, [8.0]);
    // Groups of three 2 apart, trimmed 5 at the start, measured to their outer edge.
    let grouped = StrokeRepeat {
        group_count: 3,
        group_pitch: 2.0,
        trims: [5.0, 0.0],
        trim_measure: TrimMeasure::Outside,
        ..repeat(Distribute::Pitch(20.0))
    };
    let at = positions(&grouped, (60.0, OPEN), 1.0, &[], MOST_OBJECTS);
    // The first group's outer edge at 5: its center at 5 + 2 + 1 = 8.
    assert_eq!(&at[..3], [6.0, 8.0, 10.0]);
}

#[test]
fn anchors_center_a_group_or_the_space_between_two() {
    let run = repeat(Distribute::Pitch(10.0));
    // Beyond a single anchor the pitch runs as it is, both ways, to the ends.
    let at = positions(&run, (40.0, OPEN), 1.0, &[group(13.0)], MOST_OBJECTS);
    assert_near(&at, &[3.0, 13.0, 23.0, 33.0]);
    let at = positions(&run, (40.0, OPEN), 1.0, &[between(20.0)], MOST_OBJECTS);
    assert_near(&at, &[5.0, 15.0, 25.0, 35.0]);
    // Between two, it stretches for whole steps: 4 of 8.75 rather than 3.5 of 10.
    let at = positions(
        &run,
        (60.0, OPEN),
        1.0,
        &[group(10.0), group(45.0)],
        MOST_OBJECTS,
    );
    assert_near(&at, &[0.0, 10.0, 18.75, 27.5, 36.25, 45.0, 55.0]);
    // From the group after one space to the one before the next: 15 to 45 in 3 steps.
    let at = positions(
        &run,
        (60.0, OPEN),
        1.0,
        &[between(10.0), between(50.0)],
        MOST_OBJECTS,
    );
    assert_near(&at, &[5.0, 15.0, 25.0, 35.0, 45.0, 55.0]);
    // Two groups where one fits: each asks for its own.
    let at = positions(
        &run,
        (20.0, OPEN),
        1.0,
        &[group(8.0), group(12.0)],
        MOST_OBJECTS,
    );
    assert_near(&at, &[8.0, 12.0]);
}

#[test]
fn anchors_too_close_for_a_group_each_share_one_and_stay_centered() {
    let run = repeat(Distribute::Pitch(10.0));
    let open = |anchors: &[RepeatAnchor]| positions(&run, (60.0, OPEN), 1.0, anchors, MOST_OBJECTS);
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
        let at = positions(&run, (lap, CLOSED), 1.0, &[between(0.0)], MOST_OBJECTS);
        assert_near(&at, &[lap * 0.5]);
    }
}

#[test]
fn the_space_about_an_anchor_is_the_steps_beside_it() {
    let run = repeat(Distribute::Pitch(10.0));
    // 5 steps of 9 round a lap of 45, not one of 10 and the others of 8.75.
    let at = positions(&run, (45.0, CLOSED), 1.0, &[between(0.0)], MOST_OBJECTS);
    assert_near(&at, &[4.5, 13.5, 22.5, 31.5, 40.5]);
    // Between two others, as the closer side: 2 steps and a half of 8, then 26 in 3 steps.
    let anchors = [group(0.0), between(20.0), group(50.0)];
    let at = positions(&run, (50.0, OPEN), 1.0, &anchors, MOST_OBJECTS);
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
    let at = positions(
        &run,
        (50.0, OPEN),
        1.0,
        &[denser(group(10.0)), group(30.0)],
        MOST_OBJECTS,
    );
    assert_near(&at, &[0.0, 10.0, 15.0, 20.0, 25.0, 30.0, 40.0, 50.0]);
    // The space centered on one is as wide as its pitch; the run's comes before it.
    let at = positions(
        &run,
        (40.0, OPEN),
        1.0,
        &[denser(between(20.0))],
        MOST_OBJECTS,
    );
    assert_near(&at, &[7.5, 17.5, 22.5, 27.5, 32.5, 37.5]);
    // One that is no length leaves the run's.
    for pitch in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let odd = RepeatAnchor {
            pitch: Some(pitch),
            ..group(20.0)
        };
        let at = positions(&run, (40.0, OPEN), 1.0, &[odd], MOST_OBJECTS);
        assert_near(&at, &[0.0, 10.0, 20.0, 30.0, 40.0]);
    }
}

#[test]
fn anchors_on_a_closed_line_go_round_unless_it_is_trimmed() {
    let run = repeat(Distribute::Pitch(10.0));
    // One anchor on a lap of 44: 4 steps of 11, round the start.
    let at = positions(&run, (44.0, CLOSED), 1.0, &[group(12.0)], MOST_OBJECTS);
    assert_near(&at, &[1.0, 12.0, 23.0, 34.0]);
    // The space between two centered on the start: half a step either side of it.
    let at = positions(&run, (40.0, CLOSED), 1.0, &[between(0.0)], MOST_OBJECTS);
    assert_near(&at, &[5.0, 15.0, 25.0, 35.0]);
    // Measured to the groups' outer edges, it has no edge to keep from.
    let outside = StrokeRepeat {
        trim_measure: TrimMeasure::Outside,
        ..run.clone()
    };
    let at = positions(&outside, (44.0, CLOSED), 3.0, &[group(12.0)], MOST_OBJECTS);
    assert_near(&at, &[1.0, 12.0, 23.0, 34.0]);
    let at = positions(&outside, (10.0, CLOSED), 6.0, &[group(5.0)], MOST_OBJECTS);
    assert_near(&at, &[5.0]);
    // The groups about its start stand once.
    let anchors = [between(1.8), between(10.2)];
    let at = positions(
        &repeat(Distribute::Pitch(3.6)),
        (12.0, CLOSED),
        1.0,
        &anchors,
        MOST_OBJECTS,
    );
    assert_near(&at, &[0.0, 3.6, 8.4]);
    // Trimmed, it has two ends: the pitch runs as it is.
    let trimmed = StrokeRepeat {
        trims: [5.0, 0.0],
        ..run
    };
    let at = positions(&trimmed, (44.0, CLOSED), 1.0, &[group(12.0)], MOST_OBJECTS);
    assert_near(&at, &[12.0, 22.0, 32.0, 42.0]);
}

#[test]
fn a_repeat_lays_out_its_limit_at_most_and_tries_no_object_past_an_end() {
    // Ten thousand groups of a million objects: the first hundred of them.
    let mut crowd = repeat(Distribute::Count(10_000));
    crowd.group_count = usize::MAX;
    crowd.group_pitch = 1e-6;
    let at = positions(&crowd, (40.0, OPEN), 1.0, &[], 100);
    assert_eq!(at.len(), 100);
    // A group far wider than the line, about its middle: only those on it, found at once.
    let mut wide = repeat(Distribute::Count(1));
    wide.group_count = MOST_OBJECTS;
    wide.group_pitch = 10.0;
    let at = positions(&wide, (40.0, OPEN), 1.0, &[], MOST_OBJECTS);
    assert_near(&at, &[5.0, 15.0, 25.0, 35.0]);
}

#[test]
fn a_count_goes_round_a_closed_line_whole() {
    // One space after each, the last back to the first.
    let anchored = |groups, at| {
        let counted = repeat(Distribute::Count(groups));
        positions(&counted, (40.0, CLOSED), 1.0, &[at], MOST_OBJECTS)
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
            let at = positions(
                &repeat(distribute),
                (40.0, closed),
                1.0,
                &anchors,
                MOST_OBJECTS,
            );
            assert_near(&at, &[10.0, 30.0]);
        }
    }
    // A pitch that would draw without end stops.
    let dust = repeat(Distribute::Pitch(1e-9));
    for anchors in [&[][..], &[group(10.0), group(30.0)][..]] {
        assert!(positions(&dust, (40.0, OPEN), 1.0, anchors, MOST_OBJECTS).len() <= MOST + 2);
    }
}

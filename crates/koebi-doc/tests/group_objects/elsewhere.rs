//! A group shown elsewhere: by an instance, along a path, by a pattern.

use std::sync::Arc;

use koebi_doc::eval::{Evaluator, Program, Step};
use koebi_doc::kinds::{constant, group_object, instance_object};
use koebi_doc::ops::{self, OpError, SetOrigin, Shape};
use koebi_doc::transforms::close;
use koebi_doc::{Document, NodeId, SocketRef, Value};
use koebi_geom::{Point, Rect, Transform, Vector};

use super::common::{self, along};
use super::{SHIFT, Scene, assert_near, content, drawn_by, draws, linked, scene, square, world};

#[test]
fn a_linked_copy_of_a_group_is_an_instance_showing_what_becomes_of_it() {
    let Scene {
        mut doc,
        group,
        members: [_, high],
        others: [first, second],
        ..
    } = scene();
    // Turned, moved, clipping, half its opacity and hidden: the instance shows its own layer.
    let turned = Transform {
        location: Vector::new(3.0, -2.0),
        rotation: core::f64::consts::FRAC_PI_2,
        ..Transform::IDENTITY
    };
    let before = content(&doc);
    let instance = linked(&mut doc, group);
    let kind = doc
        .graph()
        .node(instance)
        .expect("a node")
        .kind()
        .id()
        .to_owned();
    assert_eq!(kind, instance_object::KIND.id);
    assert_eq!(ops::source_of(&doc, instance), Some(group));
    assert_eq!(ops::customization(&doc, instance), []);
    // Its draws are the instance's: picking one finds it.
    let shows = [square(0.0, 10.0, SHIFT), square(3.0, 4.0, SHIFT)];
    assert_near(&drawn_by(&doc, instance), &shows);
    // It shows what the group clips, a member it takes, and nothing of its place.
    ops::clip_inside(&mut doc, &[first], group).expect("clipped");
    let inside = ops::stack_in(&doc, group).expect("its stack");
    ops::move_to_stack(&mut doc, &[second], ops::StackPlace::Top(inside)).expect("taken");
    ops::set_transform(&mut doc, group, turned).expect("moved");
    ops::set_visible(&mut doc, group, false).expect("hidden");
    ops::set_opacity(&mut doc, group, 0.5).expect("faded");
    // Each once: what the group's stack draws, the coverage of what it clips too, is one layer.
    let shows = [
        square(0.0, 10.0, SHIFT),
        square(3.0, 4.0, SHIFT),
        square(-4.0, 8.0, SHIFT),
        square(4.0, 6.0, SHIFT),
    ];
    assert_near(&drawn_by(&doc, instance), &shows);
    assert!(
        drawn_by(&doc, high).is_empty(),
        "the group itself is hidden"
    );
    // A group in no space shows nothing, rather than its members where they lie.
    let flat = Transform {
        scale: Vector::new(0.0, 1.0),
        ..turned
    };
    ops::set_transform(&mut doc, group, flat).expect("flattened");
    assert_near(&drawn_by(&doc, instance), &[]);
    while doc.undo_labels().last() != Some("Duplicate linked") {
        assert!(doc.undo());
    }
    assert!(doc.undo());
    assert_eq!(content(&doc), before);
}

/// What `evaluator`, kept from one edit to the next, draws of `doc`, checked against a fresh
/// one's.
#[track_caller]
fn kept(evaluator: &mut Evaluator, doc: &Document) -> Vec<Arc<Program>> {
    let programs = evaluator.programs(doc).to_vec();
    assert_eq!(programs, Evaluator::new().programs(doc));
    programs
}

#[test]
fn an_instance_of_a_group_follows_every_change_the_group_reads() {
    // What moves the group: a parent, then a group holding it.
    for has_parent in [true, false] {
        let Scene {
            mut doc,
            stack,
            group,
            members: [low, high],
            others: [clipped, carrier],
        } = scene();
        ops::clip_inside(&mut doc, &[clipped], group).expect("clipped");
        let shape = Shape::Rectangle(Vector::new(7.0, 7.0));
        let mask = ops::add_shape(&mut doc, stack, shape).expect("a square");
        ops::use_as_mask(&mut doc, &[mask], group).expect("masked");
        let drives = doc.add_node(constant::boolean::KIND).expect("a value");
        let clip = SocketRef::new(group, group_object::CLIP.index());
        doc.link(SocketRef::new(drives, 0), clip).expect("linked");
        // All it holds follows an object that stays: the group moves without them, so that what
        // it shows elsewhere, in its own space, moves the other way.
        let still = Shape::Rectangle(Vector::new(1.0, 1.0));
        let still = ops::add_shape(&mut doc, stack, still).expect("a square");
        for object in [low, high, clipped] {
            ops::parent(&mut doc, object, still).expect("parented");
        }
        linked(&mut doc, group);
        let carrier = if has_parent {
            ops::parent(&mut doc, group, carrier).expect("parented");
            carrier
        } else {
            ops::group(&mut doc, &[group]).expect("grouped")
        };
        let mut evaluator = Evaluator::new();
        let mut last = kept(&mut evaluator, &doc);
        for step in 0..6 {
            match step {
                0 => ops::set_property(&mut doc, drives, 0, Value::Bool(true)),
                1 => ops::set_location(&mut doc, clipped, Vector::new(1.0, 2.0)),
                2 => ops::set_location(&mut doc, carrier, Vector::new(5.0, 5.0)),
                3 => ops::set_location(&mut doc, mask, Vector::new(0.5, 1.5)),
                4 => ops::set_visible(&mut doc, mask, false),
                _ => ops::set_location(&mut doc, group, Vector::new(-3.0, 1.0)),
            }
            .expect("edited");
            let now = kept(&mut evaluator, &doc);
            assert_ne!(now, last, "step {step} changes the page ({has_parent})");
            last = now;
        }
    }
}

#[test]
fn an_instance_takes_a_group_as_its_source_but_none_showing_it() {
    let Scene {
        mut doc,
        group,
        members: [low, high],
        others: [first, second],
        ..
    } = scene();
    let instance = linked(&mut doc, first);
    let sorted = |mut objects: Vec<NodeId>| {
        objects.sort_unstable();
        objects
    };
    assert_eq!(
        ops::sources(&doc, instance),
        sorted(vec![group, low, high, first, second])
    );
    ops::set_source(&mut doc, instance, group).expect("shows the group");
    assert_eq!(ops::source_of(&doc, instance), Some(group));
    // The instance lies where the first square's copy did, and shows the group from its origin.
    let place = world(&doc, instance).translation();
    assert_eq!(place, Vector::new(104.0, 0.0));
    let shift = place - world(&doc, group).translation();
    let shows = [square(0.0, 10.0, shift), square(3.0, 4.0, shift)];
    assert_near(&drawn_by(&doc, instance), &shows);
    // In the group, it would show itself.
    let other = linked(&mut doc, first);
    ops::set_source(&mut doc, other, second).expect("shows the second");
    let inside = ops::stack_in(&doc, group).expect("its stack");
    ops::move_to_stack(&mut doc, &[other], ops::StackPlace::Top(inside)).expect("taken");
    assert_eq!(
        ops::sources(&doc, other),
        sorted(vec![low, high, first, second])
    );
    assert_eq!(ops::set_source(&mut doc, other, group), Err(OpError::Cycle));
    assert_eq!(
        ops::move_to_stack(&mut doc, &[instance], ops::StackPlace::Top(inside)),
        Err(OpError::Cycle)
    );
    // An instance has no layer of its own to show.
    assert_eq!(
        ops::set_source(&mut doc, instance, other),
        Err(OpError::WrongKind(other))
    );
}

#[test]
fn moving_a_groups_origin_moves_neither_it_nor_what_shows_it() {
    let Scene {
        mut doc,
        stack,
        group,
        members: [low, _],
        others: [clipped, _],
    } = scene();
    ops::clip_inside(&mut doc, &[clipped], group).expect("clipped");
    let instance = linked(&mut doc, group);
    let place = world(&doc, instance).translation();
    let shows: Vec<Rect> = draws(&doc).into_iter().map(|(_, at)| at).collect();
    let origin = SetOrigin::ToPoint(Point::new(-5.0, 5.0));
    ops::set_origin(&mut doc, &mut Evaluator::new(), group, origin).expect("moved");
    let after: Vec<Rect> = draws(&doc).into_iter().map(|(_, at)| at).collect();
    assert_near(&after, &shows);
    assert_ne!(world(&doc, instance).translation(), place);
    // Nor its motifs in a pattern: the page's origin lies at the same points of the lattice.
    let host = ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(90.0, 90.0)))
        .expect("a square");
    ops::add_pattern_fill(&mut doc, host, group).expect("a pattern");
    let repeated = |doc: &Document| -> Vec<Point> {
        let to_group = world(doc, group).inverse().expect("a space");
        let program = Evaluator::new().programs(doc)[0].clone();
        (program.steps().iter())
            .filter_map(|step| match step {
                Step::Pattern { lattice, .. } => {
                    let at = lattice.motif.apply(to_group.apply(Point::ORIGIN));
                    Some(lattice.origin + (at - Point::ORIGIN))
                }
                _ => None,
            })
            .collect()
    };
    let motifs = repeated(&doc);
    assert_eq!(motifs.len(), 1);
    let origin = SetOrigin::ToPoint(Point::new(2.0, -3.0));
    ops::set_origin(&mut doc, &mut Evaluator::new(), group, origin).expect("moved");
    assert!(repeated(&doc)[0].distance(motifs[0]) < 1e-9);
    // Copies along a path cannot follow it: refused, nothing moved.
    let line = common::path_through(&mut doc, stack, &[(0.0, 50.0), (60.0, 50.0)]);
    let copies = along(&mut doc, line, group, 3);
    let before = content(&doc);
    let origin = SetOrigin::ToPoint(Point::ORIGIN);
    let refused = ops::set_origin(&mut doc, &mut Evaluator::new(), group, origin);
    assert_eq!(refused.map(|_| ()), Err(OpError::Shared));
    assert_eq!(content(&doc), before);
    ops::remove_modifier(&mut doc, line, copies).expect("removed");
    ops::delete(&mut doc, host).expect("deleted");
    // Baked into its members, its transform would change what the instance shows.
    let applied = ops::apply_transform(&mut doc, group, ops::Apply::All);
    assert_eq!(applied, Err(OpError::Shared));
    let low_place = world(&doc, low);
    ops::delete(&mut doc, instance).expect("deleted");
    ops::apply_transform(&mut doc, group, ops::Apply::All).expect("applied");
    assert!(close(world(&doc, low), low_place, 1e-9));
}

#[test]
fn a_group_is_copied_along_a_path_and_repeated_by_a_pattern() {
    let Scene {
        mut doc,
        stack,
        group,
        members: [low, _],
        others: [first, _],
    } = scene();
    let line = common::path_through(&mut doc, stack, &[(0.0, 50.0), (60.0, 50.0)]);
    let copies = along(&mut doc, line, group, 3);
    assert_eq!(ops::copied_by(&doc, copies), Some(group));
    assert!(ops::contents(&doc, copies).contains(&group));
    assert_eq!(ops::customization(&doc, line), []);
    // Two draws a copy, each the line's.
    let along = drawn_by(&doc, line);
    let sides: Vec<i64> = along
        .iter()
        .map(|bounds| {
            #[allow(clippy::cast_possible_truncation, reason = "a small side")]
            let side = bounds.width().round() as i64;
            side
        })
        .filter(|&side| side == 10 || side == 4)
        .collect();
    assert_eq!(sides, [10, 4, 10, 4, 10, 4]);
    let paint = ops::add_pattern_fill(&mut doc, first, group).expect("a pattern");
    assert!(ops::paints(&doc, first).any(|of| of == paint));
    let instance = linked(&mut doc, first);
    // An instance has no layer of its own, and a member would be filled with itself.
    let before = content(&doc);
    for (object, motif, error) in [
        (first, instance, OpError::WrongKind(instance)),
        (low, group, OpError::Cycle),
    ] {
        assert_eq!(ops::add_pattern_fill(&mut doc, object, motif), Err(error));
        assert_eq!(content(&doc), before);
    }
}

/// Review of #517: the coverage all a group clips shares weighed once for each of them, so that
/// Along Paths and Arrays left out copies of what the canvas draws easily.
#[test]
fn what_an_object_clips_shares_what_it_is_cut_by_in_the_weight_of_its_copies() {
    // Cut by the layer of several members, by the outline of a single one, by a path object's.
    for case in 0..3 {
        copies_of_what_clips(case);
    }
}

fn copies_of_what_clips(case: usize) {
    let Scene {
        mut doc,
        stack,
        group,
        members,
        ..
    } = scene();
    // A thousand segments, and thirty squares cut by them.
    let round: Vec<(f64, f64)> = (0..1000)
        .map(|at| (f64::from(at) * 0.01, f64::from(at % 2)))
        .collect();
    let heavy = common::path_through(&mut doc, stack, &round);
    let inside = ops::stack_in(&doc, group).expect("its stack");
    let shape = common::polyline(&round);
    let heavy = if case == 0 {
        heavy
    } else {
        // Filled alone: an outline.
        ops::delete(&mut doc, heavy).expect("deleted");
        let mut closed = shape;
        closed.subpaths[0].closed = true;
        ops::add_shape(&mut doc, stack, Shape::Path(closed)).expect("a shape")
    };
    let content = if case == 2 { heavy } else { group };
    if case == 1 {
        for member in members {
            ops::delete(&mut doc, member).expect("deleted");
        }
    }
    if case < 2 {
        ops::move_to_stack(&mut doc, &[heavy], ops::StackPlace::Top(inside)).expect("taken");
    }
    let clipped: Vec<NodeId> = (0..30)
        .map(|_| {
            let shape = Shape::Rectangle(Vector::new(2.0, 2.0));
            ops::add_shape(&mut doc, stack, shape).expect("a square")
        })
        .collect();
    ops::clip_inside(&mut doc, &clipped, content).expect("clipped");
    let line = common::path_through(&mut doc, stack, &[(0.0, 50.0), (60.0, 50.0)]);
    along(&mut doc, line, content, 60);
    let small = |bounds: &Rect| (bounds.width() - 2.0).abs() < 1e-9;
    let copies = drawn_by(&doc, line).into_iter().filter(small).count();
    assert_eq!(copies, 60 * clipped.len(), "case {case}");
}

//! Groups as objects (ADR 0028): what a group clips, beside its own stack; its layer in its own
//! space, shown by instances, Along Paths and patterns; what refers to an instance of one; and
//! what becomes of all that when the group is ungrouped or its origin moves.

use std::sync::Arc;

use koebi_doc::eval::{Evaluator, Program, Step, StepCoverage, StepId};
use koebi_doc::kinds::{
    constant, group_object, instance_object, layer_coverage, merge, path_object,
};
use koebi_doc::ops::{self, Deviation, Held, OpError, SetOrigin, Shape};
use koebi_doc::transforms::{self, close};
use koebi_doc::{Collections, Document, Graph, NodeId, SocketRef, Value};
use koebi_geom::{Affine, Point, Rect, Transform, Vector};

mod common;

use common::along;

/// How far linked copies are put.
const SHIFT: Vector = Vector::new(100.0, 0.0);

/// A document of one page: a group of two squares, the lower one 10 wide at the origin and the
/// upper one 4 wide at (3, 0), and above it two squares more.
struct Scene {
    doc: Document,
    stack: NodeId,
    group: NodeId,
    /// Its members, bottom first.
    members: [NodeId; 2],
    /// The two others, bottom first: 6 wide at (4, 0), 8 wide at (-4, 0).
    others: [NodeId; 2],
}

fn scene() -> Scene {
    let (mut doc, page) = ops::new_document().expect("a document");
    let [low, high, first, second] =
        [(0.0, 10.0), (3.0, 4.0), (4.0, 6.0), (-4.0, 8.0)].map(|(x, side)| {
            let shape = Shape::Rectangle(Vector::new(side, side));
            let object = ops::add_shape(&mut doc, page.stack, shape).expect("a square");
            ops::set_location(&mut doc, object, Vector::new(x, 0.0)).expect("placed");
            object
        });
    let group = ops::group(&mut doc, &[low, high]).expect("a group");
    Scene {
        doc,
        stack: page.stack,
        group,
        members: [low, high],
        others: [first, second],
    }
}

/// What a document holds, to compare after undoing.
fn content(doc: &Document) -> (Graph, Collections) {
    let (graph, collections, ..) = doc.content();
    (graph.clone(), collections.clone())
}

/// What the first page draws, as a tree: an object's name for what it draws, `[…]` for a merge,
/// `mask(content | coverage)` for a mask, `outline` for an outline's coverage.
fn shown(doc: &Document, names: &[(NodeId, &str)]) -> String {
    let program = Evaluator::new().programs(doc)[0].clone();
    program
        .root()
        .map_or_else(String::new, |root| tree(&program, root, names))
}

fn tree(program: &Program, id: StepId, names: &[(NodeId, &str)]) -> String {
    let again = |id: StepId| tree(program, id, names);
    match &program.steps()[id.0] {
        Step::Draw(draw) => names
            .iter()
            .find(|(named, _)| Some(*named) == draw.object)
            .map_or("?", |(_, name)| name)
            .to_owned(),
        Step::Merge(inputs) => {
            let inner: Vec<String> = inputs.iter().map(|input| again(input.step)).collect();
            format!("[{}]", inner.join(", "))
        }
        Step::Mask {
            content, coverage, ..
        } => match coverage {
            StepCoverage::Outline { .. } => format!("mask({} | outline)", again(*content)),
            StepCoverage::Layer(layer) => {
                format!("mask({} | {})", again(*content), again(*layer))
            }
        },
        other => format!("{other:?}"),
    }
}

/// The bounds of what each draw of the first page's program covers, bottom first, with the
/// object picking it finds.
fn draws(doc: &Document) -> Vec<(Option<NodeId>, Rect)> {
    let program = Evaluator::new().programs(doc)[0].clone();
    (program.steps().iter())
        .filter_map(|step| match step {
            Step::Draw(draw) => Some((draw.object, draw.outline.bounds())),
            _ => None,
        })
        .collect()
}

/// The bounds of the draws of `object`.
fn drawn_by(doc: &Document, object: NodeId) -> Vec<Rect> {
    (draws(doc).into_iter())
        .filter(|&(of, _)| of == Some(object))
        .map(|(_, bounds)| bounds)
        .collect()
}

/// The square `side` wide centered at `x` on the horizontal axis, moved by `shift`.
fn square(x: f64, side: f64, shift: Vector) -> Rect {
    let half = Vector::new(side / 2.0, side / 2.0);
    let center = Point::new(x, 0.0) + shift;
    Rect::new(center - half, center + half)
}

fn assert_near(found: &[Rect], expected: &[Rect]) {
    let near = |a: Rect, b: Rect| a.min.distance(b.min) < 1e-9 && a.max.distance(b.max) < 1e-9;
    assert!(
        found.len() == expected.len() && found.iter().zip(expected).all(|(&a, &b)| near(a, b)),
        "{found:?} instead of {expected:?}"
    );
}

fn world(doc: &Document, object: NodeId) -> Affine {
    transforms::world(doc.graph(), object)
}

fn linked(doc: &mut Document, object: NodeId) -> NodeId {
    ops::duplicate_linked(doc, &[object], SHIFT).expect("a linked copy")[0].copy
}

#[test]
fn what_a_group_clips_draws_over_its_stack_inside_it_and_apart_from_it() {
    let Scene {
        mut doc,
        group,
        members: [low, high],
        others: [first, second],
        ..
    } = scene();
    let names = [
        (low, "low"),
        (high, "high"),
        (first, "first"),
        (second, "second"),
    ];
    assert_eq!(shown(&doc, &names), "[[low, high], first, second]");
    let before = content(&doc);
    let places = [first, second].map(|object| world(&doc, object));
    let steps = doc.undo_labels().count();
    ops::clip_inside(&mut doc, &[first, second], group).expect("clipped");
    assert_eq!(doc.undo_labels().count(), steps + 1, "one step");
    // Over what its stack draws, each inside where that covers.
    assert_eq!(
        shown(&doc, &names),
        "[[low, high], mask(first | [low, high]), mask(second | [low, high])]"
    );
    // Its members and what it clips lie in two stacks.
    assert_eq!(ops::held(&doc, high), Some(Held::Member(group)));
    assert_eq!(ops::held(&doc, first), Some(Held::Clipped(group)));
    let (inside, clip) = (ops::stack_in(&doc, group), ops::clip_stack(&doc, group));
    assert_ne!(inside, clip);
    let layers = |stack: Option<NodeId>| -> Vec<NodeId> {
        ops::layers(&doc, stack.expect("a stack"))
            .map(|(_, layer)| layer)
            .collect()
    };
    assert_eq!(layers(inside), [low, high]);
    assert_eq!(layers(clip), [first, second]);
    let mut held = vec![low, high, first, second];
    held.sort_unstable();
    assert_eq!(ops::holds(&doc, group), held);
    assert_eq!(ops::customization(&doc, group), []);
    // Each where it lay, and moving with the group.
    for (object, place) in [first, second].into_iter().zip(places) {
        assert!(close(world(&doc, object), place, 1e-9));
        assert_eq!(transforms::holder(doc.graph(), object), Some(group));
    }
    assert!(doc.undo());
    assert_eq!(content(&doc), before);
    // Clipping to its first child too, then masked: the first child's clip, what it clips, its
    // masks.
    ops::set_clip_to_first(&mut doc, group, true).expect("clips to it");
    ops::clip_inside(&mut doc, &[first], group).expect("clipped");
    ops::use_as_mask(&mut doc, &[second], group).expect("masked");
    let stack = "[low, mask(high | outline)]";
    assert_eq!(
        shown(&doc, &names),
        format!("mask([{stack}, mask(first | {stack})] | second)")
    );
}

#[test]
fn what_a_group_clips_is_released_above_it_and_its_emptied_clip_stack_goes() {
    let Scene {
        mut doc,
        stack,
        group,
        members: [low, high],
        others: [first, second],
    } = scene();
    ops::clip_inside(&mut doc, &[first], group).expect("clipped");
    let clip = ops::clip_stack(&doc, group).expect("a clip stack");
    let place = world(&doc, first);
    ops::release(&mut doc, &[first]).expect("released");
    let layers: Vec<NodeId> = ops::layers(&doc, stack).map(|(_, layer)| layer).collect();
    assert_eq!(layers, [group, first, second]);
    assert!(close(world(&doc, first), place, 1e-9));
    assert!(doc.graph().node(clip).is_none());
    // Its own stack stays, empty or not: a member released from it goes nowhere.
    let inside = ops::stack_in(&doc, group).expect("its stack");
    ops::release(&mut doc, &[low]).expect("nothing to release");
    ops::delete(&mut doc, low).expect("deleted");
    ops::delete(&mut doc, high).expect("deleted");
    assert_eq!(ops::stack_in(&doc, group), Some(inside));
    // A group clips neither itself nor what holds it.
    let outer = ops::group(&mut doc, &[group]).expect("a group");
    for (object, error) in [(group, OpError::WrongKind(group)), (outer, OpError::Cycle)] {
        assert_eq!(ops::clip_inside(&mut doc, &[object], group), Err(error));
    }
}

#[test]
fn members_and_clipped_objects_grouped_keep_the_order_they_drew_in() {
    let Scene {
        mut doc,
        group,
        members: [low, high],
        others: [first, second],
        ..
    } = scene();
    ops::clip_inside(&mut doc, &[first, second], group).expect("clipped");
    // What the group clips draws over its members, the lowest of the former included.
    let made = ops::group(&mut doc, &[first, high, low]).expect("a group");
    let inside = ops::stack_in(&doc, made).expect("its stack");
    let layers: Vec<NodeId> = ops::layers(&doc, inside).map(|(_, layer)| layer).collect();
    assert_eq!(layers, [low, high, first]);
}

#[test]
fn ungrouping_releases_what_the_group_clips_and_its_masks() {
    let Scene {
        mut doc,
        stack,
        group,
        members: [low, high],
        others: [clipped, mask],
    } = scene();
    ops::clip_inside(&mut doc, &[clipped], group).expect("clipped");
    ops::use_as_mask(&mut doc, &[mask], group).expect("masked");
    ops::set_location(&mut doc, group, Vector::new(20.0, 5.0)).expect("moved");
    let before = content(&doc);
    let held = [low, high, clipped, mask];
    let places = held.map(|object| world(&doc, object));
    let steps = doc.undo_labels().count();
    // Nothing it held is lost: its members, then the others above them as they drew.
    assert_eq!(ops::ungroup(&mut doc, group), Ok(held.to_vec()));
    assert_eq!(doc.undo_labels().count(), steps + 1, "one step");
    let layers: Vec<NodeId> = ops::layers(&doc, stack).map(|(_, layer)| layer).collect();
    assert_eq!(layers, held);
    for (object, place) in held.into_iter().zip(places) {
        assert!(close(world(&doc, object), place, 1e-9));
    }
    // Nothing of its clip stack nor of its coverage is left behind.
    let left = |id: &str| {
        (doc.graph().nodes())
            .filter(|node| node.kind().id() == id)
            .count()
    };
    assert_eq!(
        [left(merge::KIND.id), left(layer_coverage::KIND.id)],
        [1, 0]
    );
    assert!(doc.undo());
    assert_eq!(content(&doc), before);
}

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
        for step in 0..4 {
            match step {
                0 => ops::set_property(&mut doc, drives, 0, Value::Bool(true)),
                1 => ops::set_location(&mut doc, clipped, Vector::new(1.0, 2.0)),
                2 => ops::set_location(&mut doc, carrier, Vector::new(5.0, 5.0)),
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
    let shows = [square(0.0, 10.0, SHIFT), square(3.0, 4.0, SHIFT)];
    // The instance lies where the first square's copy did.
    let place = world(&doc, instance).translation() - world(&doc, group).translation();
    assert!((place - Vector::new(104.0, 0.0) + world(&doc, group).translation()).length() < 1e-9);
    let found = drawn_by(&doc, instance);
    assert_eq!(found.len(), shows.len());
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
fn an_instance_of_a_group_made_single_is_a_group_of_its_own() {
    let Scene {
        mut doc,
        group,
        members: [low, high],
        others: [clipped, mask],
        ..
    } = scene();
    ops::clip_inside(&mut doc, &[clipped], group).expect("clipped");
    ops::use_as_mask(&mut doc, &[mask], group).expect("masked");
    ops::set_clip_to_first(&mut doc, group, true).expect("clips to it");
    let collection = ops::add_collection(&mut doc, "Parts", None).expect("a collection");
    ops::link_to_collection(&mut doc, collection, low).expect("in it");
    let instance = linked(&mut doc, group);
    ops::set_opacity(&mut doc, instance, 0.5).expect("faded");
    let (place, before) = (world(&doc, instance), content(&doc));
    let covers =
        |doc: &Document| -> Vec<Rect> { draws(doc).into_iter().map(|(_, at)| at).collect() };
    let shows = covers(&doc);
    assert!(ops::can_make_single(&doc, instance));
    let steps = doc.undo_labels().count();
    ops::make_single(&mut doc, instance).expect("made single");
    assert_eq!(doc.undo_labels().count(), steps + 1, "one step");
    assert_eq!(ops::type_of(&doc, instance), Some(group_object::KIND.id));
    assert!(ops::clips_to_first(&doc, instance));
    assert_eq!(ops::opacity(&doc, instance).map(|it| it.value), Some(0.5));
    assert!(close(world(&doc, instance), place, 1e-9));
    assert_eq!(ops::customization(&doc, instance), []);
    // The same is drawn, by objects of its own.
    assert_near(&covers(&doc), &shows);
    assert_eq!(drawn_by(&doc, instance), []);
    let copies = ops::holds(&doc, instance);
    assert_eq!(copies.len(), 4);
    assert!(
        ![low, high, clipped, mask]
            .iter()
            .any(|held| copies.contains(held))
    );
    let members = &doc.collections().get(collection).expect("there").members;
    assert_eq!(members.len(), 2);
    // What becomes of the group no longer changes it.
    ops::delete(&mut doc, group).expect("deleted");
    assert_eq!(ops::holds(&doc, instance), copies);
    assert!(doc.undo() && doc.undo());
    assert_eq!(content(&doc), before);
}

#[test]
fn an_instance_made_single_takes_what_drives_its_groups_clip() {
    let Scene { mut doc, group, .. } = scene();
    let drives = doc.add_node(constant::boolean::KIND).expect("a value");
    ops::set_property(&mut doc, drives, 0, Value::Bool(true)).expect("set");
    let clip = |object: NodeId| SocketRef::new(object, group_object::CLIP.index());
    doc.link(SocketRef::new(drives, 0), clip(group))
        .expect("linked");
    let instance = linked(&mut doc, group);
    ops::make_single(&mut doc, instance).expect("made single");
    let source = transforms::source(doc.graph(), clip(instance)).expect("driven");
    assert_eq!(source.node, drives);
    assert_eq!(ops::customization(&doc, instance), []);
}

#[test]
fn moving_a_groups_origin_moves_neither_it_nor_what_shows_it() {
    let Scene {
        mut doc,
        group,
        members: [low, _],
        others: [clipped, _],
        ..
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
        others: [first, _],
        ..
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
    assert_eq!(
        ops::add_pattern_fill(&mut doc, first, instance),
        Err(OpError::WrongKind(instance))
    );
}

#[test]
fn a_layer_wired_straight_into_what_a_group_clips_goes_back_in_a_stack() {
    let Scene {
        mut doc,
        group,
        others: [first, _],
        ..
    } = scene();
    let layer = SocketRef::new(first, path_object::LAYER.index());
    let entered = (doc.graph().links_from(layer).next())
        .expect("in a stack")
        .id;
    doc.apply(koebi_doc::Edit::Unlink(entered))
        .expect("unlinked");
    let clipped = SocketRef::new(group, group_object::CLIPPED.index());
    let link = doc.link(layer, clipped).expect("linked");
    assert_eq!(
        ops::customization(&doc, group),
        [Deviation::Unstacked(link)]
    );
    ops::reset_to_automatic(&mut doc, &[group]).expect("reset");
    assert_eq!(ops::customization(&doc, group), []);
    assert_eq!(ops::held(&doc, first), Some(Held::Clipped(group)));
}

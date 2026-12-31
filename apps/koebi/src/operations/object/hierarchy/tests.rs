use koebi_doc::ops::Shape;
use koebi_doc::{Document, Selection};
use koebi_geom::Vector;

use super::*;
use crate::operations::{APPLICATION, find, run};

/// A square 10 wide on `stack`, its center at (`x`, `y`).
fn square(document: &mut Document, stack: NodeId, (x, y): (f64, f64)) -> NodeId {
    let shape = Shape::Rectangle(Vector::new(10.0, 10.0));
    let square = ops::add_shape(document, stack, shape).unwrap();
    ops::set_location(document, square, Vector::new(x, y)).unwrap();
    square
}

/// Selects `objects` alone, the last active.
fn select(session: &mut Session, objects: &[NodeId]) {
    let mut selection = Selection::default();
    for &object in objects {
        selection.select(object);
    }
    session.select(APPLICATION, selection).unwrap();
}

/// The labels of the steps to undo, the last first.
fn steps(session: &Session) -> Vec<String> {
    let labels = session.document().undo_labels().map(str::to_owned);
    let mut labels: Vec<String> = labels.collect();
    labels.reverse();
    labels
}

/// A session over two squares on a page, `a` and `b`, with no step.
fn session() -> (Session, NodeId, NodeId, NodeId) {
    let (mut document, page) = ops::new_document().unwrap();
    let a = square(&mut document, page.stack, (20.0, 20.0));
    let b = square(&mut document, page.stack, (60.0, 20.0));
    document.reset_history();
    (Session::new(document), page.stack, a, b)
}

#[test]
fn group_and_ungroup_select_what_they_make_as_steps() {
    let (mut session, _, a, b) = session();
    assert!(!find(GROUP.id).unwrap().poll(&session));
    select(&mut session, &[a, b]);
    assert!(find(GROUP.id).unwrap().poll(&session));
    assert!(!find(UNGROUP.id).unwrap().poll(&session));
    assert_eq!(run(GROUP.id, &mut session), Some(Outcome::Done(None)));
    let &[group] = session.selection().objects() else {
        panic!("the group alone selected");
    };
    assert_eq!(session.selection().active(), Some(group));
    assert!(is_group(&session, group));
    assert_eq!(run(UNGROUP.id, &mut session), Some(Outcome::Done(None)));
    assert_eq!(session.selection().objects(), [a, b]);
    assert!(session.document().graph().node(group).is_none());
    assert_eq!(steps(&session)[..3], ["Ungroup", "Group", "Select"]);
}

#[test]
fn a_group_that_would_lie_in_what_a_member_shows_is_refused_and_said() {
    use koebi_doc::kinds::{instance_object, merge};
    use koebi_doc::{SocketRef, ops::OpError};

    let (mut document, page) = ops::new_document().unwrap();
    let t = square(&mut document, page.stack, (20.0, 20.0));
    let holder = ops::group(&mut document, &[t]).unwrap();
    let instance = document.add_node(instance_object::KIND).unwrap();
    let source = SocketRef::new(instance, instance_object::SOURCE.index());
    document
        .link(SocketRef::new(holder, group_object::LAYER.index()), source)
        .unwrap();
    let layer = SocketRef::new(instance, instance_object::LAYER.index());
    let stack = SocketRef::new(page.stack, merge::LAYERS.index());
    document.link(layer, stack).unwrap();
    ops::move_in_stack(&mut document, instance, 0).unwrap();
    assert_eq!(
        ops::group(&mut document.clone(), &[instance, t]),
        Err(OpError::Cycle)
    );
    document.reset_history();
    let mut session = Session::new(document);
    select(&mut session, &[instance, t]);
    let before = steps(&session);
    assert!(matches!(
        run(GROUP.id, &mut session),
        Some(Outcome::Refused(_))
    ));
    assert_eq!(steps(&session), before);
}

#[test]
fn parent_to_active_parents_the_others_and_says_which_it_could_not() {
    let (mut document, page) = ops::new_document().unwrap();
    let member = square(&mut document, page.stack, (20.0, 20.0));
    let group = ops::group(&mut document, &[member]).unwrap();
    let other = square(&mut document, page.stack, (60.0, 20.0));
    document.reset_history();
    let mut session = Session::new(document);
    // The active object alone: no other to parent.
    select(&mut session, &[member]);
    assert!(!find(PARENT_TO_ACTIVE.id).unwrap().poll(&session));
    // The group holds the active member: refused, and said; no step.
    select(&mut session, &[group, member]);
    let before = steps(&session);
    let refused = run(PARENT_TO_ACTIVE.id, &mut session);
    assert_eq!(
        refused,
        Some(Outcome::Refused(
            "1 object could not be parented to the active one: it would close a loop.".to_owned()
        ))
    );
    assert_eq!(steps(&session), before);
    // With another one, that one is parented, in one step.
    select(&mut session, &[group, other, member]);
    let said = run(PARENT_TO_ACTIVE.id, &mut session);
    assert!(matches!(said, Some(Outcome::Done(Some(_)))), "{said:?}");
    let graph = session.document().graph();
    assert_eq!(transforms::parent(graph, other), Some(member));
    assert_eq!(transforms::parent(graph, group), None);
    assert_eq!(steps(&session)[0], "Parent to Active");
}

#[test]
fn clear_parent_runs_for_children_alone_in_each_way() {
    use koebi_doc::transforms::close;

    let (mut session, _, a, b) = session();
    select(&mut session, &[a, b]);
    for action in [&CLEAR, &CLEAR_KEEP_TRANSFORM, &CLEAR_INVERSE] {
        assert!(!find(action.id).unwrap().poll(&session));
    }
    select(&mut session, &[b, a]);
    assert_eq!(
        run(PARENT_TO_ACTIVE.id, &mut session),
        Some(Outcome::Done(None))
    );
    // The parent moved: the child follows.
    session
        .run("Move", |document| {
            ops::set_location(document, a, Vector::new(30.0, 25.0))
        })
        .unwrap();
    let world = |session: &Session| transforms::world(session.document().graph(), b);
    let placed = world(&session);
    for (action, label) in [
        (&CLEAR, "Clear Parent"),
        (&CLEAR_KEEP_TRANSFORM, "Clear and Keep Transformation"),
        (&CLEAR_INVERSE, "Clear Parent Inverse"),
    ] {
        assert!(find(action.id).unwrap().poll(&session));
        assert_eq!(run(action.id, &mut session), Some(Outcome::Done(None)));
        assert_eq!(steps(&session)[0], label);
        let graph = session.document().graph();
        let parent = transforms::parent(graph, b);
        match action.id {
            id if id == CLEAR.id => {
                // Back where its own transform puts it.
                assert_eq!(parent, None);
                assert!(!close(world(&session), placed, 1e-9));
            }
            id if id == CLEAR_KEEP_TRANSFORM.id => {
                assert_eq!(parent, None);
                assert!(close(world(&session), placed, 1e-9));
            }
            _ => {
                // The parent stays; the child moves by its whole transform.
                assert_eq!(parent, Some(a));
                assert!(!close(world(&session), placed, 1e-9));
            }
        }
        assert!(session.undo().unwrap());
        assert!(close(world(&session), placed, 1e-9));
    }
}

#[test]
fn only_object_mode_groups_and_parents() {
    let (mut session, _, a, b) = session();
    select(&mut session, &[a, b]);
    session.set_mode(Mode::Edit).unwrap();
    for action in [&GROUP, &PARENT_TO_ACTIVE] {
        assert!(!find(action.id).unwrap().poll(&session));
    }
}

#[test]
fn ungrouping_nested_groups_selects_their_objects_whichever_comes_first() {
    use koebi_doc::Value;
    use koebi_doc::kinds::path_object;

    for inner_first in [true, false] {
        let (mut document, page) = ops::new_document().unwrap();
        let a = square(&mut document, page.stack, (20.0, 20.0));
        let b = square(&mut document, page.stack, (60.0, 20.0));
        let c = square(&mut document, page.stack, (100.0, 20.0));
        let inner = ops::group(&mut document, &[a, b]).unwrap();
        let outer = ops::group(&mut document, &[inner, c]).unwrap();
        // Hidden: ungrouped, it stays unselected, as Select All would leave it.
        let visible = path_object::VISIBLE.index();
        ops::set_property(&mut document, c, visible, Value::Bool(false)).unwrap();
        document.reset_history();
        let mut session = Session::new(document);
        let groups = if inner_first {
            [inner, outer]
        } else {
            [outer, inner]
        };
        select(&mut session, &groups);
        assert_eq!(run(UNGROUP.id, &mut session), Some(Outcome::Done(None)));
        let mut objects = session.selection().objects().to_vec();
        objects.sort_unstable();
        assert_eq!(objects, [a, b], "inner first: {inner_first}");
        let graph = session.document().graph();
        assert!(graph.node(inner).is_none() && graph.node(outer).is_none());
        assert_eq!(steps(&session), ["Ungroup", "Select"]);
    }
}

/// Review of #517: ungrouped, a group shown elsewhere left its instances empty, unsaid.
#[test]
fn a_group_shown_elsewhere_stays_grouped_and_it_is_said() {
    let (mut document, page) = ops::new_document().unwrap();
    let [a, b] = [20.0, 60.0].map(|x| square(&mut document, page.stack, (x, 20.0)));
    let [shown, alone] = [a, b].map(|object| ops::group(&mut document, &[object]).unwrap());
    let far = Vector::new(0.0, 50.0);
    let copy = ops::duplicate_linked(&mut document, &[shown], far).unwrap()[0].copy;
    document.reset_history();
    let mut session = Session::new(document);
    // Alone, refused, with no step.
    select(&mut session, &[shown]);
    let one = "1 group could not be ungrouped: instances, copies, patterns or nodes use it.";
    let refused = Some(Outcome::Refused(one.to_owned()));
    assert_eq!(run(UNGROUP.id, &mut session), refused);
    assert_eq!(steps(&session), ["Select"]);
    // With another, which is ungrouped.
    select(&mut session, &[shown, alone]);
    let done = Some(Outcome::Done(Some(one.to_owned())));
    assert_eq!(run(UNGROUP.id, &mut session), done);
    assert_eq!(session.selection().objects(), [shown, b]);
    assert_eq!(steps(&session)[0], "Ungroup");
    let document = session.document();
    assert!(document.graph().node(alone).is_none());
    assert_eq!(ops::source_of(document, copy), Some(shown));
    // Its instance made single, it is.
    let single = session.run("Make Single", |document| ops::make_single(document, copy));
    assert!(single.is_ok());
    select(&mut session, &[shown]);
    assert_eq!(run(UNGROUP.id, &mut session), Some(Outcome::Done(None)));
    assert_eq!(session.selection().objects(), [a]);
}

/// Two groups on a page: the second, placed by a measure of its member in the world, whose
/// parent is the first. The session, the groups and that member.
fn placed_by_its_member() -> (Session, NodeId, NodeId, NodeId) {
    use koebi_doc::SocketRef;
    use koebi_doc::kinds::{geometry_info, path_object};

    let (mut document, page) = ops::new_document().unwrap();
    let [a, b] = [20.0, 60.0].map(|x| square(&mut document, page.stack, (x, 20.0)));
    let outside = ops::group(&mut document, &[a]).unwrap();
    ops::parent(&mut document, b, outside).unwrap();
    let placed = ops::group(&mut document, &[b]).unwrap();
    let info = document.add_node(geometry_info::KIND).unwrap();
    let mut link = |from: (NodeId, usize), to: (NodeId, usize)| {
        let [from, to] = [from, to].map(|(node, index)| SocketRef::new(node, index));
        ops::link_into(&mut document, &[], from, to, 0).unwrap();
    };
    link(
        (b, path_object::WORLD_GEOMETRY.index()),
        (info, geometry_info::GEOMETRY.index()),
    );
    link(
        (info, geometry_info::CENTER.index()),
        (placed, group_object::LOCATION.index()),
    );
    document.reset_history();
    (Session::new(document), outside, placed, b)
}

#[test]
fn a_parent_whose_child_would_lie_in_a_group_it_places_stays_and_it_is_said() {
    let (mut session, _, placed, member) = placed_by_its_member();
    select(&mut session, &[member]);
    let one = "1 object kept its parent: it would lie in a group that it places, which would \
               close a loop.";
    for action in [&CLEAR, &CLEAR_KEEP_TRANSFORM] {
        let refused = Some(Outcome::Refused(one.to_owned()));
        assert_eq!(run(action.id, &mut session), refused);
        assert_eq!(steps(&session), ["Select"]);
    }
    // With another child, whose parent goes.
    let page = transforms::stack_of(session.document().graph(), placed).unwrap();
    let other = session.run("Add", |document| {
        let other = square(document, page, (100.0, 20.0));
        ops::parent(document, other, placed).map(|()| other)
    });
    let other = other.unwrap();
    select(&mut session, &[member, other]);
    let done = Some(Outcome::Done(Some(one.to_owned())));
    assert_eq!(run(CLEAR.id, &mut session), done);
    let graph = session.document().graph();
    assert_eq!(transforms::parent(graph, other), None);
    assert!(transforms::parent(graph, member).is_some());
    // Its parent kept, the inverse alone goes: nothing to say.
    assert_eq!(
        run(CLEAR_INVERSE.id, &mut session),
        Some(Outcome::Done(None))
    );
}

#[test]
fn a_group_whose_child_would_lie_in_one_it_places_stays_grouped_and_it_is_said() {
    let (mut session, outside, placed, member) = placed_by_its_member();
    select(&mut session, &[outside]);
    let one = "1 group could not be ungrouped: an object would lie in a group that it places, \
               which would close a loop.";
    let refused = Some(Outcome::Refused(one.to_owned()));
    assert_eq!(run(UNGROUP.id, &mut session), refused);
    assert_eq!(steps(&session), ["Select"]);
    // The placed group is read by nothing: it is ungrouped, then the other may be.
    select(&mut session, &[outside, placed]);
    let done = Some(Outcome::Done(Some(one.to_owned())));
    assert_eq!(run(UNGROUP.id, &mut session), done);
    assert_eq!(session.selection().objects(), [outside, member]);
    select(&mut session, &[outside]);
    assert_eq!(run(UNGROUP.id, &mut session), Some(Outcome::Done(None)));
}

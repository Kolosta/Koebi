//! What the operations do when they would close a cycle through a measure: an object lying in the
//! space of what is outside a group may place that group, until it would lie in the group's
//! space. Refused then, but what deletes, which leaves the link that closes the cycle invalid.

use koebi_doc::kinds::{geometry_info, group_object, object_info, path_object};
use koebi_doc::ops::{self, ClearParent, OpError, Reach, Shape, StackPlace};
use koebi_doc::{Document, Invalid, LinkId, LinkStatus, NodeId, transforms};
use koebi_geom::Vector;

use super::refer;
use super::regions::{link, measured, stroked};

/// A document where a measure of an object places the group holding it.
struct Placed {
    doc: Document,
    /// The measured object: its geometry in the world gives the group's location.
    object: NodeId,
    group: NodeId,
    /// The group outside the other whose space the object lies in.
    outside: NodeId,
    /// The link giving the group's location.
    placing: LinkId,
}

/// How the measured object lies in the group.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Lies {
    /// Its member, parented outside.
    Member,
    /// Clipped inside a member parented outside.
    Clipped,
    /// Masking a member parented outside.
    Masking,
}

impl Placed {
    fn new(lies: Lies) -> Self {
        let (mut doc, stack, object, _) = stroked();
        let mut small = || {
            let shape = Shape::Rectangle(Vector::new(4.0, 4.0));
            ops::add_shape(&mut doc, stack, shape).expect("a shape")
        };
        let [other, host] = [small(), small()];
        let outside = ops::group(&mut doc, &[other]).expect("a group");
        let member = if lies == Lies::Member { object } else { host };
        ops::parent(&mut doc, member, outside).expect("parented");
        match lies {
            Lies::Member => {}
            Lies::Clipped => ops::clip_inside(&mut doc, &[object], host).expect("clipped"),
            Lies::Masking => ops::use_as_mask(&mut doc, &[object], host).expect("a mask"),
        }
        let group = ops::group(&mut doc, &[member]).expect("a group");
        let info = measured(&mut doc, object, path_object::WORLD_GEOMETRY.index());
        let location = (group, group_object::LOCATION.index());
        let placing = link(&mut doc, (info, geometry_info::MAX.index()), location);
        let placed = Self {
            doc,
            object,
            group,
            outside,
            placing,
        };
        assert!(placed.is_placed(), "{lies:?}");
        placed
    }

    fn is_placed(&self) -> bool {
        let status = self.doc.graph().status(self.placing);
        matches!(status, Some(LinkStatus::Valid(_)))
    }

    /// Checks that `edit` is refused for the cycle it would close, and changes nothing.
    fn refuses<R>(&mut self, what: &str, edit: impl FnOnce(&mut Document) -> Result<R, OpError>) {
        let before = self.doc.graph().clone();
        let steps = self.doc.undo_labels().count();
        assert_eq!(edit(&mut self.doc).err(), Some(OpError::Cycle), "{what}");
        assert_eq!(self.doc.graph(), &before, "{what}");
        assert_eq!(self.doc.undo_labels().count(), steps, "{what}");
        assert!(self.is_placed(), "{what}");
    }
}

#[test]
fn clearing_a_parent_never_puts_an_object_in_the_space_it_places() {
    let mut placed = Placed::new(Lies::Member);
    let object = placed.object;
    for mode in [ClearParent::Clear, ClearParent::KeepTransform] {
        placed.refuses("cleared", |doc| ops::clear_parent(doc, object, mode));
    }
    // The parent stays, so its space.
    ops::clear_parent(&mut placed.doc, object, ClearParent::Inverse).expect("its inverse cleared");
    assert!(placed.is_placed());
    // Out of the group, nothing holds it any more.
    let page = transforms::stack_of(placed.doc.graph(), placed.group).expect("the page's");
    ops::move_to_stack(&mut placed.doc, &[object], StackPlace::Top(page)).expect("moved out");
    ops::clear_parent(&mut placed.doc, object, ClearParent::Clear).expect("cleared");
    assert!(placed.is_placed());
}

#[test]
fn ungrouping_never_puts_a_child_in_the_space_it_places() {
    let mut placed = Placed::new(Lies::Member);
    let outside = placed.outside;
    placed.refuses("ungrouped", |doc| ops::ungroup(doc, outside));
}

#[test]
fn releasing_never_puts_an_object_in_the_space_it_places() {
    for lies in [Lies::Clipped, Lies::Masking] {
        let mut placed = Placed::new(lies);
        let object = placed.object;
        placed.refuses("released", |doc| ops::release(doc, &[object]));
    }
    // Grouped or moved, a mask is released first.
    let mut placed = Placed::new(Lies::Masking);
    let (object, group) = (placed.object, placed.group);
    placed.refuses("grouped", |doc| ops::group(doc, &[object]));
    let inside = ops::stack_in(&placed.doc, group).expect("the group's stack");
    placed.refuses("moved", |doc| {
        ops::move_to_stack(doc, &[object], StackPlace::Top(inside))
    });
    let page = transforms::stack_of(placed.doc.graph(), group).expect("the page's");
    ops::move_to_stack(&mut placed.doc, &[object], StackPlace::Top(page)).expect("moved out");
    assert!(placed.is_placed());
}

#[test]
fn deleting_a_parent_leaves_the_link_that_then_closes_a_cycle_invalid() {
    for with_inputs in [true, false] {
        let mut placed = Placed::new(Lies::Member);
        let outside = placed.outside;
        if with_inputs {
            ops::delete(&mut placed.doc, outside).expect("deleted");
        } else {
            ops::remove_nodes(&mut placed.doc, &[], &[outside], Reach::Alone).expect("removed");
        }
        let graph = placed.doc.graph();
        assert!(graph.node(outside).is_none());
        assert_eq!(transforms::parent(graph, placed.object), None);
        let cycle = Some(LinkStatus::Invalid(Invalid::Cycle));
        assert_eq!(graph.status(placed.placing), cycle);
        assert!(placed.doc.undo());
        assert!(placed.is_placed());
    }
}

#[test]
fn a_reference_never_takes_an_object_out_of_its_group() {
    // An object placed by itself: the link is invalid. Then it goes in a group, by a link made
    // after that one.
    let (mut doc, _, object, _) = stroked();
    let info = doc.add_node(object_info::KIND).expect("an Object Info");
    let input = object_info::OBJECT.index();
    refer(&mut doc, info, input, Some(object)).expect("referred");
    let location = (object, path_object::LOCATION.index());
    let own = link(&mut doc, (info, object_info::LOCATION.index()), location);
    let group = ops::group(&mut doc, &[object]).expect("a group");
    let cycle = Some(LinkStatus::Invalid(Invalid::Cycle));
    assert_eq!(doc.graph().status(own), cycle);
    // Reading the group, that link would be valid, and the one that puts the object in the group
    // the newest of a cycle.
    let before = doc.graph().statuses().clone();
    let refused = refer(&mut doc, info, input, Some(group));
    assert_eq!(refused, Err(OpError::Cycle));
    assert_eq!(doc.graph().statuses(), &before);
}

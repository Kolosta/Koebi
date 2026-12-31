//! How a cluster differs from its canonical form ([`super`]): each input of an object walked,
//! its layer first, every way it differs reported as a [`Deviation`].

use core::ops::ControlFlow;

use super::super::modifiers::{self, Chain, MAX_CHAIN, is_geometry_modifier};
use super::super::{
    Graph, Link, NodeId, SocketRef, ellipse, fill, group_object, instance_object, instanced_fill,
    is_kind, merge, path_data, path_object, pattern_fill, placement, polygon, rectangle, stroke,
    transforms,
};
use super::Deviation;
use crate::graph::{KindRef, LinkStatus, Node};
use crate::kinds::{
    along_path, geometry_info, layer_coverage, object_to_geometry, paint_to_geometry,
};

/// Reports to `found` each way `object`'s cluster differs, until it breaks.
pub(super) fn walk(
    graph: &Graph,
    object: NodeId,
    found: &mut dyn FnMut(Deviation) -> ControlFlow<()>,
) -> ControlFlow<()> {
    let Some(sockets) = placement(graph, object) else {
        return ControlFlow::Continue(());
    };
    layer(graph, SocketRef::new(object, sockets.layer), found)?;
    if is_kind(graph, object, path_object::KIND.id) {
        geometry(
            graph,
            SocketRef::new(object, path_object::GEOMETRY.index()),
            found,
        )?;
        paints(graph, object, found)?;
        arranged(graph, object, found)?;
    } else if is_kind(graph, object, group_object::KIND.id) {
        let content = SocketRef::new(object, group_object::CONTENT.index());
        if graph.links_into(content).is_empty() {
            found(Deviation::Missing(content))?;
        }
        stack(graph, content, found)?;
    } else if let Some(link) = first_into(
        graph,
        SocketRef::new(object, instance_object::SOURCE.index()),
    ) {
        let local = transforms::of_local_layer(graph, link.from).is_some();
        if !local || !valid(graph, link) {
            found(Deviation::Foreign(link.id))?;
        }
    }
    stack(graph, SocketRef::new(object, sockets.clipped), found)?;
    masks(graph, SocketRef::new(object, sockets.masks), found)
}

/// Where layer output `from` goes: one holder at most, and nothing else.
fn layer(
    graph: &Graph,
    from: SocketRef,
    found: &mut dyn FnMut(Deviation) -> ControlFlow<()>,
) -> ControlFlow<()> {
    let mut holders = 0_usize;
    for link in graph.links_from(from) {
        if !valid(graph, link) {
            found(Deviation::Foreign(link.id))?;
        } else if holds(graph, link.to) {
            holders += 1;
        } else {
            found(Deviation::Detour(link.id))?;
        }
    }
    if holders > 1 {
        found(Deviation::Holders)?;
    }
    ControlFlow::Continue(())
}

/// The geometry chain into `input`, from the object's node up to its source.
fn geometry(
    graph: &Graph,
    mut input: SocketRef,
    found: &mut dyn FnMut(Deviation) -> ControlFlow<()>,
) -> ControlFlow<()> {
    const SOURCES: [(&str, usize); 5] = [
        (path_data::KIND.id, path_data::GEOMETRY.index()),
        (rectangle::KIND.id, rectangle::GEOMETRY.index()),
        (ellipse::KIND.id, ellipse::GEOMETRY.index()),
        (polygon::KIND.id, polygon::GEOMETRY.index()),
        (
            object_to_geometry::KIND.id,
            object_to_geometry::RESULT.index(),
        ),
    ];
    // A loop is closed by a link kept invalid. What the loop shares is the loop's: that link
    // is all the chain reports until it is dropped, or a copy of the chain would loop again.
    let modifier = |link: &Link| {
        link.from.index == modifiers::RESULT && is_geometry_modifier(graph, link.from.node)
    };
    let mut on = input;
    for _ in 0..MAX_CHAIN {
        let Some(link) = first_into(graph, on) else {
            break;
        };
        if !valid(graph, link) {
            return found(Deviation::Foreign(link.id));
        }
        if !modifier(link) {
            break;
        }
        on = SocketRef::new(link.from.node, modifiers::INPUT);
    }
    // No loop, then: the bound is a guard.
    let mut is_shared = false;
    for _ in 0..MAX_CHAIN {
        let Some(link) = first_into(graph, input) else {
            return found(Deviation::Missing(input));
        };
        let node = link.from.node;
        // Another object's geometry drives it.
        if placement(graph, node).is_some() {
            return ControlFlow::Continue(());
        }
        let Some(KindRef::Static(kind)) = graph.node(node).map(Node::kind) else {
            return found(Deviation::Foreign(link.id));
        };
        let gives = |&(id, output): &(&str, usize)| id == kind.id && output == link.from.index;
        let source = SOURCES.iter().any(gives);
        if !source && !modifier(link) {
            return found(Deviation::Foreign(link.id));
        }
        // The nearest shared node is copied with what feeds it: one report.
        if !is_shared && !feeds_one(graph, link.from) {
            is_shared = true;
            found(Deviation::Shared(link.id))?;
        }
        if source {
            return ControlFlow::Continue(());
        }
        input = SocketRef::new(node, modifiers::INPUT);
    }
    ControlFlow::Continue(())
}

/// The instancing chain into path object `object`'s Arranged input: Arrays and Along Paths,
/// each feeding the next alone, the first copying the object's own drawing, an Along Path
/// following the object's own geometry and copying an object's own layer, or nothing.
/// Empty, the object shows its drawing, which a link straight into it shows too: no operation
/// makes that link.
fn arranged(
    graph: &Graph,
    object: NodeId,
    found: &mut dyn FnMut(Deviation) -> ControlFlow<()>,
) -> ControlFlow<()> {
    let end = Chain::Instancing.end(object);
    let drawing = Chain::Instancing.start(object);
    let mut input = end;
    let mut is_shared = false;
    // A loop is closed by a link kept invalid, which ends the walk: the bound is a guard.
    for _ in 0..MAX_CHAIN {
        let Some(link) = first_into(graph, input) else {
            return if input == end {
                ControlFlow::Continue(())
            } else {
                found(Deviation::Missing(input))
            };
        };
        if !valid(graph, link) {
            return found(Deviation::Foreign(link.id));
        }
        if Some(link.from) == drawing {
            return if input == end {
                found(Deviation::Foreign(link.id))
            } else {
                ControlFlow::Continue(())
            };
        }
        let is_instancing = link.from.index == modifiers::RESULT
            && Chain::of(graph, link.from.node) == Some(Chain::Instancing);
        if !is_instancing {
            return found(Deviation::Foreign(link.id));
        }
        // The nearest shared node is copied with what feeds it: one report.
        if !is_shared && !feeds_one(graph, link.from) {
            is_shared = true;
            found(Deviation::Shared(link.id))?;
        }
        if is_kind(graph, link.from.node, along_path::KIND.id) {
            along(graph, object, link.from.node, found)?;
        }
        input = SocketRef::new(link.from.node, modifiers::INPUT);
    }
    ControlFlow::Continue(())
}

/// The inputs of Along Path `node` of path object `object`'s instancing chain but what it adds
/// to: the path it follows, the object's own geometry; what it copies, nothing or an object's
/// own layer.
fn along(
    graph: &Graph,
    object: NodeId,
    node: NodeId,
    found: &mut dyn FnMut(Deviation) -> ControlFlow<()>,
) -> ControlFlow<()> {
    let path = SocketRef::new(node, along_path::PATH.index());
    let geometry = SocketRef::new(object, path_object::LOCAL_GEOMETRY.index());
    match first_into(graph, path) {
        None => found(Deviation::Missing(path))?,
        Some(link) if link.from != geometry || !valid(graph, link) => {
            found(Deviation::Foreign(link.id))?;
        }
        Some(_) => {}
    }
    let content = SocketRef::new(node, along_path::CONTENT.index());
    if let Some(link) = first_into(graph, content) {
        let is_own_layer = transforms::of_local_layer(graph, link.from).is_some();
        if !is_own_layer || !valid(graph, link) {
            found(Deviation::Foreign(link.id))?;
        }
    }
    ControlFlow::Continue(())
}

/// The paints of path object `object`: paint nodes, each painting it alone.
fn paints(
    graph: &Graph,
    object: NodeId,
    found: &mut dyn FnMut(Deviation) -> ControlFlow<()>,
) -> ControlFlow<()> {
    let kinds = [
        (fill::KIND.id, fill::PAINT.index()),
        (stroke::KIND.id, stroke::PAINT.index()),
        (pattern_fill::KIND.id, pattern_fill::PAINT.index()),
        (instanced_fill::KIND.id, instanced_fill::PAINT.index()),
    ];
    for link in links_into(graph, SocketRef::new(object, path_object::PAINTS.index())) {
        let paint = kinds.iter().any(|&(kind, output)| {
            is_kind(graph, link.from.node, kind) && link.from.index == output
        });
        if !paint || !valid(graph, link) {
            found(Deviation::Foreign(link.id))?;
        } else if !feeds_one(graph, link.from) {
            found(Deviation::Shared(link.id))?;
        }
    }
    ControlFlow::Continue(())
}

/// What enters stack input `input` (a group's content, what an object clips): a Merge of its
/// own, when anything does.
fn stack(
    graph: &Graph,
    input: SocketRef,
    found: &mut dyn FnMut(Deviation) -> ControlFlow<()>,
) -> ControlFlow<()> {
    let Some(link) = first_into(graph, input) else {
        return ControlFlow::Continue(());
    };
    let merged =
        is_kind(graph, link.from.node, merge::KIND.id) && link.from.index == merge::LAYER.index();
    if !valid(graph, link) {
        found(Deviation::Foreign(link.id))
    } else if !merged {
        found(Deviation::Unstacked(link.id))
    } else if !feeds_one(graph, link.from) {
        found(Deviation::Shared(link.id))
    } else {
        ControlFlow::Continue(())
    }
}

/// The masks entering `input`: Layer coverages of their own, each of an object's layer.
fn masks(
    graph: &Graph,
    input: SocketRef,
    found: &mut dyn FnMut(Deviation) -> ControlFlow<()>,
) -> ControlFlow<()> {
    for link in links_into(graph, input) {
        let coverage = link.from.node;
        let of_object = is_kind(graph, coverage, layer_coverage::KIND.id)
            && link.from.index == layer_coverage::COVERAGE.index()
            && first_into(
                graph,
                SocketRef::new(coverage, layer_coverage::LAYER.index()),
            )
            .is_some_and(|of| {
                placement(graph, of.from.node).is_some_and(|sockets| sockets.layer == of.from.index)
            });
        if !of_object || !valid(graph, link) {
            found(Deviation::Foreign(link.id))?;
        } else if !feeds_one(graph, link.from) {
            found(Deviation::Shared(link.id))?;
        }
    }
    ControlFlow::Continue(())
}

/// Whether input `to` holds a layer: a stack's (a Merge's) layers, a coverage among an
/// object's masks, or an object's stack input itself (its content, what it clips), which that
/// object's [`Deviation::Unstacked`] puts in a stack.
pub(super) fn holds(graph: &Graph, to: SocketRef) -> bool {
    (is_kind(graph, to.node, merge::KIND.id) && to.index == merge::LAYERS.index())
        || (to.index == layer_coverage::LAYER.index()
            && transforms::masked(graph, to.node).is_some())
        || transforms::holds_stack(graph, to)
}

/// Whether output `from` feeds one input alone. What a node's other outputs give (the values
/// it passes through, which drive others) is no sharing, nor is what only measures the paint or
/// the geometry of an object: a Paint to Geometry, a Geometry Info. A copy of the node would
/// leave those with the old one.
fn feeds_one(graph: &Graph, from: SocketRef) -> bool {
    let measures = |link: &&Link| {
        is_kind(graph, link.to.node, paint_to_geometry::KIND.id)
            || is_kind(graph, link.to.node, geometry_info::KIND.id)
    };
    let fed = graph.links_from(from).filter(|link| !measures(link));
    fed.take(2).count() < 2
}

/// Whether `link` carries its value: not kept invalid.
pub(super) fn valid(graph: &Graph, link: &Link) -> bool {
    matches!(graph.status(link.id), Some(LinkStatus::Valid(_)))
}

/// The first link into `input`.
fn first_into(graph: &Graph, input: SocketRef) -> Option<&Link> {
    graph
        .links_into(input)
        .first()
        .and_then(|&id| graph.link_of(id))
}

/// The links into `input`, in order.
fn links_into(graph: &Graph, input: SocketRef) -> impl Iterator<Item = &Link> {
    graph
        .links_into(input)
        .iter()
        .filter_map(|&id| graph.link_of(id))
}

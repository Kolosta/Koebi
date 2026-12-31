//! The regions paints cover (ADR 0043): an object made of what another's paints cover
//! ([`paints_to_object`]), and why a paint covers no region of its own ([`uncovered`]), which
//! Paint to Geometry then does not give: what the Node Graph says of the link.

use super::{
    CollectionId, Document, Evaluator, Graph, Held, LinkId, LinkStatus, MergeEntry, NodeId,
    OpError, SocketRef, add, add_filled, clips_to_first, edit_collection, held, link, opacity,
    placement, put_at, set_input, stack_entry, transaction,
};
use crate::kinds::{
    fill, instanced_fill, object_to_geometry, paint_to_geometry, path_object, pattern_fill, stroke,
    switch::paint as switch,
};
use crate::transforms;
use crate::value::{BlendMode, ObjectPaints, SocketEnum, SocketValue, StrokeUnits, Value};

/// Adds an object of what `paints` of `object` cover, read by an Object to Geometry: it follows
/// `object`'s shape and paints as they change, and takes any fill, stroke or modifier. Its fill
/// shows it as the topmost of those paints does now ([`Evaluator::ink`]), the only one when they
/// are several. It lies where `object` does, just above it in its stack, blended, parented and in
/// the collections as it is, and moves freely from there. Where it would not show, but shape what
/// others show, it goes above them: above the object a mask masks, and the group clipped to its
/// first child when `object` is, or lies in, that child. `object` itself is left as it is.
/// Returns the object added; one undo step.
///
/// # Errors
///
/// [`OpError::NoNode`] or [`OpError::WrongKind`] when `object` is no object;
/// [`OpError::NothingCovered`] when none of those paints covers a region; [`OpError::Customized`]
/// when it is in no stack or in several; [`OpError::Degenerate`] when its space cannot be
/// inverted (a scale of zero up its chain); or when an edit fails. Nothing changed then.
pub fn paints_to_object(
    doc: &mut Document,
    evaluator: &mut Evaluator,
    object: NodeId,
    paints: ObjectPaints,
) -> Result<NodeId, OpError> {
    let graph = doc.graph();
    if graph.node(object).is_none() {
        return Err(OpError::NoNode(object));
    }
    placement(graph, object).ok_or(OpError::WrongKind(object))?;
    let stacked = shown_with(doc, object);
    let (entered, stack) = stack_entry(doc, stacked)?;
    let above = graph.position_of(entered).map(|position| position + 1);
    let own = graph.merge_entry(entered).filter(|_| stacked == object);
    let entry = MergeEntry {
        visible: true,
        ..own.unwrap_or_default()
    };
    let parent = transforms::parent_source(graph, object);
    let world = transforms::world(graph, object);
    let faded = opacity(doc, object).map_or(1.0, |opacity| opacity.value);
    let collections: Vec<CollectionId> = doc.collections().of(object).map(|c| c.id).collect();
    let ink = evaluator
        .ink(doc, object, paints)
        .ok_or(OpError::NothingCovered(object))?;
    // It closes no cycle: all that reads the new object reads `object` already, by its stack.
    transaction(doc, "Convert to object", |doc| {
        let region = add(doc, object_to_geometry::KIND)?;
        let from = Value::Object(Some(object));
        set_input(doc, region, object_to_geometry::OBJECT.index(), from)?;
        let paints = Value::Enum(ObjectPaints::KIND, paints.index());
        set_input(doc, region, object_to_geometry::PAINTS.index(), paints)?;
        let shape = SocketRef::new(region, object_to_geometry::RESULT.index());
        let (added, paint) = add_filled(doc, shape, stack, above, entry)?;
        let blend = Value::Enum(BlendMode::KIND, ink.blend.index());
        set_input(doc, paint, fill::COLOR.index(), ink.color.into_value())?;
        set_input(doc, paint, fill::OPACITY.index(), ink.opacity.into_value())?;
        set_input(doc, paint, fill::BLEND.index(), blend)?;
        set_input(doc, added, path_object::OPACITY.index(), faded.into_value())?;
        if let Some(parent) = parent {
            let space = SocketRef::new(added, path_object::PARENT.index());
            link(doc, parent, space, None, None)?;
        }
        put_at(doc, added, world)?;
        for id in collections {
            edit_collection(doc, id, |collection| {
                collection.members.insert(added);
            })?;
        }
        Ok(added)
    })
}

/// The object above which what is added beside `object` shows, whole and changing nothing else:
/// `object` itself, or the outermost whose masks, or whose first child clipping the others, it
/// is or lies in.
fn shown_with(doc: &Document, object: NodeId) -> NodeId {
    let graph = doc.graph();
    let clips = |up: NodeId, group: NodeId| {
        clips_to_first(doc, group)
            && stack_entry(doc, up).is_ok_and(|(entry, _)| graph.position_of(entry) == Some(0))
    };
    core::iter::once(object)
        .chain(transforms::holders(graph, object))
        .filter_map(|up| match held(doc, up)? {
            Held::Mask(host) => Some(host),
            Held::Member(group) if clips(up, group) => Some(group),
            Held::Member(_) | Held::Clipped(_) => None,
        })
        .last()
        .unwrap_or(object)
}

/// Why a paint covers no region that the document decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Uncovered {
    /// A stroke measured in the view's pixels: it covers another region at each zoom.
    ViewStroke,
    /// A pattern or an instanced fill: it draws objects over a region.
    Picture,
}

/// Why the paint `link` of `graph` gives a Paint to Geometry covers no region. `None` when it
/// covers one, when `link` is another link or an invalid one, and for a paint that enters the
/// node group `graph` is of, or comes out of a use of one: which paint it is, its nodes do not
/// say.
///
/// Allocates nothing.
#[must_use]
pub fn uncovered(graph: &Graph, link: LinkId) -> Option<Uncovered> {
    let ends = graph.link_of(link)?;
    let is_paint = ends.to.index == paint_to_geometry::PAINT.index()
        && transforms::is_kind(graph, ends.to.node, paint_to_geometry::KIND.id);
    if !is_paint || !matches!(graph.status(link), Some(LinkStatus::Valid(_))) {
        return None;
    }
    let mut from = ends.from;
    // Through what passes a paint on as it is, to the paint: valid links close no cycle.
    loop {
        let node = graph.node(from.node)?;
        let id = node.kind().id();
        let read = |input: usize| transforms::input_value(graph, SocketRef::new(from.node, input));
        let passed = if node.is_muted() {
            node.kind().muted_input(from.index)?
        } else if id == switch::KIND.id {
            match read(switch::SWITCH.index()) {
                Some(Value::Bool(true)) => switch::TRUE.index(),
                _ => switch::FALSE.index(),
            }
        } else if id == stroke::KIND.id {
            let units = read(stroke::UNITS.index())
                .as_ref()
                .and_then(StrokeUnits::from_value);
            return (units == Some(StrokeUnits::Viewport)).then_some(Uncovered::ViewStroke);
        } else {
            let draws = id == pattern_fill::KIND.id || id == instanced_fill::KIND.id;
            return draws.then_some(Uncovered::Picture);
        };
        from = transforms::valid_source(graph, SocketRef::new(from.node, passed))?.0;
    }
}

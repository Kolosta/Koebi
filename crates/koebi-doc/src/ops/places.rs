//! Paints across a selection (ADR 0028, *the Properties, Fill, Stroke and Strokes & Fills
//! editors*; #399): a paint's place in its object, and what reads and edits the paints at one
//! place in several path objects at once, as the Fill and Stroke editors do.
//!
//! - **A place** ([`PaintPlace`]) is a family, the fills of every kind or the strokes, and a
//!   rank in it, top first: an object's top fill is at the fills' rank 0, whatever strokes lie
//!   between. A paint feeding an object twice has a place for each link; it shows at its top
//!   one ([`place_of`]). Only a link from a paint's own output counts.
//! - **The paints at a place** in several objects ([`PaintTargets`], [`paints_at`]) are those of
//!   one kind: the kind of the lead's paint there (the active object's, whose paints an editor
//!   lists). An object holding no paint there or one of another kind, and what is no path
//!   object, are left out of reading, setting, removing, muting and moving; adding gives a paint
//!   to every path object.
//! - **Reading** is done in two passes, so that an editor allocates nothing frame to frame: it
//!   finds the paints once into a list it keeps ([`paints_at`]), then reads each input of them
//!   ([`input_of`]): the lead's value as the graph decides it, whether another paint shows
//!   another, whether a link drives the lead's, and the swatch they all follow.
//! - **Setting** a color they all follow one swatch for recolors that swatch, as a Properties
//!   editor does for one paint. Otherwise each paint takes the value as its own, freed from the
//!   swatch it followed; an input another link drives keeps its link, as what shows is the
//!   link's ([`set_input_at`]). A vector's part set keeps each paint's other part
//!   ([`edit_input_at`]).
//! - **Moving** takes a paint by its row: the family's paints listed once each, at their top
//!   place, top first, as a rail shows them ([`move_paints_at`]).
//! - **Each edit is one step** for every object: setting an input, editing it per paint,
//!   following a swatch ([`follow_swatch_at`]) or freeing from it ([`free_colors_at`]), adding
//!   a paint on top ([`add_paints`]), removing ([`remove_paints_at`]), muting
//!   ([`mute_paints_at`]) and moving the paints at a place, and unlinking their inputs
//!   ([`super::unlink_inputs_at`]). An edit that changes nothing is no step.

use super::{
    Document, Edit, OpError, add, check_path_object, follow_swatch, followed_swatch, free_color,
    link, order_paints, set_input, set_swatch_color, shown_input, transaction,
};
use crate::graph::{KindRef, LinkId, NodeId, SocketRef};
use crate::kind::NodeKind;
use crate::kinds::{fill, instanced_fill, path_object, pattern_fill, stroke};
use crate::swatch::SwatchId;
use crate::transforms;
use crate::value::{SocketType, Value};

/// A family of paints, as the Fill and Stroke editors list them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PaintFamily {
    /// Solid, pattern and instanced fills.
    Fills,
    /// Strokes.
    Strokes,
}

impl PaintFamily {
    /// The family of a paint of kind `kind`; `None` for what paints nothing.
    #[must_use]
    pub fn of(kind: &KindRef) -> Option<Self> {
        let id = kind.id();
        if id == stroke::KIND.id {
            Some(Self::Strokes)
        } else if [
            fill::KIND.id,
            pattern_fill::KIND.id,
            instanced_fill::KIND.id,
        ]
        .contains(&id)
        {
            Some(Self::Fills)
        } else {
            None
        }
    }

    /// The family of node `node` of `doc`, if it is a paint.
    #[must_use]
    pub fn of_node(doc: &Document, node: NodeId) -> Option<Self> {
        Self::of(doc.graph().node(node)?.kind())
    }
}

/// A paint a node adds alone, without what it reads (a pattern fill reads its motif:
/// [`super::add_pattern_fill`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NewPaint {
    /// A solid fill.
    Fill,
    /// An instanced fill.
    InstancedFill,
    /// A stroke.
    Stroke,
}

impl NewPaint {
    /// Its node's kind, the output a path object's paints take, its family and its step.
    fn parts(self) -> (&'static NodeKind, usize, PaintFamily, &'static str) {
        match self {
            Self::Fill => (
                fill::KIND,
                fill::PAINT.index(),
                PaintFamily::Fills,
                "Add fill",
            ),
            Self::InstancedFill => (
                instanced_fill::KIND,
                instanced_fill::PAINT.index(),
                PaintFamily::Fills,
                "Add instanced fill",
            ),
            Self::Stroke => (
                stroke::KIND,
                stroke::PAINT.index(),
                PaintFamily::Strokes,
                "Add stroke",
            ),
        }
    }
}

/// A paint's place in its object: its family and its rank in it, top first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PaintPlace {
    /// Fills or strokes.
    pub family: PaintFamily,
    /// 0 for the top one of the family, as it paints last.
    pub rank: usize,
}

/// The path objects a Fill or Stroke editor edits together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaintTargets<'a> {
    /// The one whose paints it lists, the active object: its paint at a place decides the kind
    /// of the paints there.
    pub lead: NodeId,
    /// The others edited with it, each once, as [`crate::session::Selection::objects`] gives them; the
    /// lead among them counts once, and what is no path object is left out.
    pub objects: &'a [NodeId],
}

impl PaintTargets<'_> {
    /// The lead, then the other path objects.
    fn each<'s>(&'s self, doc: &'s Document) -> impl Iterator<Item = NodeId> + 's {
        let lead = self.lead;
        core::iter::once(lead)
            .chain(
                self.objects
                    .iter()
                    .copied()
                    .filter(move |&object| object != lead),
            )
            .filter(move |&object| check_path_object(doc, object).is_ok())
    }
}

/// The links into `object`'s paints from paints of family `family`, bottom first: each with
/// its position among all of the object's links of paints and the paint it brings.
fn family_links(
    doc: &Document,
    object: NodeId,
    family: PaintFamily,
) -> impl DoubleEndedIterator<Item = (usize, LinkId, NodeId)> + '_ {
    let graph = doc.graph();
    let links = if transforms::is_kind(graph, object, path_object::KIND.id) {
        graph.links_into(SocketRef::new(object, path_object::PAINTS.index()))
    } else {
        &[]
    };
    links.iter().enumerate().filter_map(move |(position, &id)| {
        let from = graph.link_of(id)?.from;
        let kind = graph.node(from.node)?.kind();
        let is_paint = kind.output(from.index) == Some(SocketType::Paint);
        (is_paint && PaintFamily::of(kind) == Some(family)).then_some((position, id, from.node))
    })
}

/// The link at `place` in `object`, its position among the object's links of paints, and the
/// paint it brings.
fn link_at(doc: &Document, object: NodeId, place: PaintPlace) -> Option<(usize, LinkId, NodeId)> {
    family_links(doc, object, place.family)
        .rev()
        .nth(place.rank)
}

/// The paint at `place` in `object`; `None` when it holds none there or is no path object.
#[must_use]
pub fn paint_at(doc: &Document, object: NodeId, place: PaintPlace) -> Option<NodeId> {
    link_at(doc, object, place).map(|(_, _, paint)| paint)
}

/// The top place of `paint` in `object`; `None` when it does not paint it.
#[must_use]
pub fn place_of(doc: &Document, object: NodeId, paint: NodeId) -> Option<PaintPlace> {
    let family = PaintFamily::of_node(doc, paint)?;
    let rank = family_links(doc, object, family)
        .rev()
        .position(|(_, _, held)| held == paint)?;
    Some(PaintPlace { family, rank })
}

/// How many paints of family `family` `object` holds, a paint feeding it twice counted twice.
#[must_use]
pub fn family_len(doc: &Document, object: NodeId, family: PaintFamily) -> usize {
    family_links(doc, object, family).count()
}

/// The paints at `place` in `targets`: the lead's, then each other object's of the same kind,
/// with their objects. Empty when the lead holds no paint there.
pub fn paints_at<'a>(
    doc: &'a Document,
    targets: &'a PaintTargets<'a>,
    place: PaintPlace,
) -> impl Iterator<Item = (NodeId, NodeId)> + 'a {
    let graph = doc.graph();
    let kind = paint_at(doc, targets.lead, place)
        .and_then(|paint| graph.node(paint))
        .map(|node| node.kind().id());
    kind.into_iter().flat_map(move |kind| {
        targets.each(doc).filter_map(move |object| {
            let paint = paint_at(doc, object, place)?;
            (graph.node(paint)?.kind().id() == kind).then_some((object, paint))
        })
    })
}

/// What paints show of one of their inputs.
#[derive(Clone, Debug, PartialEq)]
pub struct SharedInput {
    /// The lead's value, as the graph decides it.
    pub value: Value,
    /// Whether another paint shows another value.
    pub is_mixed: bool,
    /// Whether a link drives the lead's input, but a swatch's: its field is not edited.
    pub is_driven: bool,
    /// The swatch every paint's color follows, if they all follow one.
    pub followed: Option<SwatchId>,
}

/// The value input `index` of `paint` shows ([`shown_input`]).
fn shown(doc: &Document, paint: NodeId, index: usize) -> Option<Value> {
    shown_input(doc.graph(), SocketRef::new(paint, index))
}

/// What `paints`, the lead's first, show of their input `index` ([`SharedInput`]); `None`
/// when there are none, or the lead has no such input. Allocates nothing.
#[must_use]
pub fn input_of(doc: &Document, paints: &[NodeId], index: usize) -> Option<SharedInput> {
    let (&lead, others) = paints.split_first()?;
    let value = shown(doc, lead, index)?;
    let is_mixed = (others.iter()).any(|&paint| shown(doc, paint, index).as_ref() != Some(&value));
    let led = followed_swatch(doc, lead, index);
    let followed = led
        .filter(|&id| (others.iter()).all(|&paint| followed_swatch(doc, paint, index) == Some(id)));
    let is_driven =
        led.is_none() && transforms::is_driven(doc.graph(), SocketRef::new(lead, index));
    Some(SharedInput {
        value,
        is_mixed,
        is_driven,
        followed,
    })
}

/// The paints at `place` in `targets`, kept apart from the document to edit it.
///
/// # Errors
///
/// When the lead does not exist ([`OpError::NoNode`]), is no path object or holds no paint
/// there ([`OpError::WrongKind`]).
fn peers(
    doc: &Document,
    targets: &PaintTargets<'_>,
    place: PaintPlace,
) -> Result<Vec<(NodeId, NodeId)>, OpError> {
    check_path_object(doc, targets.lead)?;
    let found: Vec<_> = paints_at(doc, targets, place).collect();
    if found.is_empty() {
        return Err(OpError::WrongKind(targets.lead));
    }
    Ok(found)
}

/// The swatch the color input `index` of every paint of `found` follows, if they all follow
/// one.
fn common_swatch(doc: &Document, found: &[(NodeId, NodeId)], index: usize) -> Option<SwatchId> {
    let (&(_, first), rest) = found.split_first()?;
    let id = followed_swatch(doc, first, index)?;
    (rest.iter())
        .all(|&(_, paint)| followed_swatch(doc, paint, index) == Some(id))
        .then_some(id)
}

/// Sets input `index` of the paints at `place` in `targets` to `value`, as one step: the swatch
/// they all follow when it is a color they all follow one for, else each paint's own value,
/// freed from the swatch it followed; an input another link drives keeps its link. Returns how
/// many paints took it, a paint two objects share counting for each.
///
/// # Errors
///
/// When the lead does not exist ([`OpError::NoNode`]), is no path object or holds no paint
/// there ([`OpError::WrongKind`]), the value is not of the input's type, or an edit fails;
/// nothing changes then.
pub fn set_input_at(
    doc: &mut Document,
    targets: &PaintTargets<'_>,
    place: PaintPlace,
    index: usize,
    value: &Value,
) -> Result<usize, OpError> {
    let found = peers(doc, targets, place)?;
    let common = common_swatch(doc, &found, index);
    transaction(doc, "Set property", |doc| {
        if let (Some(id), Value::Color(color)) = (common, value) {
            set_swatch_color(doc, id, *color)?;
            return Ok(found.len());
        }
        edit_found(doc, &found, index, |_| Some(value.clone()))
    })
}

/// Sets input `index` of each paint at `place` in `targets` to what `edit` makes of the value
/// it shows, as one step: a vector's part edited keeps each paint's other part. A paint
/// following a swatch is freed from it first; an input another link drives keeps its link, and
/// one `edit` makes nothing of stays as it is. Returns how many paints took a value, a paint
/// two objects share counting for each.
///
/// # Errors
///
/// When the lead does not exist ([`OpError::NoNode`]), is no path object or holds no paint
/// there ([`OpError::WrongKind`]), a value made is not of the input's type, or an edit fails;
/// nothing changes then.
pub fn edit_input_at(
    doc: &mut Document,
    targets: &PaintTargets<'_>,
    place: PaintPlace,
    index: usize,
    edit: impl Fn(&Value) -> Option<Value>,
) -> Result<usize, OpError> {
    let found = peers(doc, targets, place)?;
    transaction(doc, "Set property", |doc| {
        edit_found(doc, &found, index, edit)
    })
}

/// Sets input `index` of each paint of `found` to what `edit` makes of the value it shows, as
/// [`edit_input_at`] does, within the caller's step.
fn edit_found(
    doc: &mut Document,
    found: &[(NodeId, NodeId)],
    index: usize,
    edit: impl Fn(&Value) -> Option<Value>,
) -> Result<usize, OpError> {
    let mut set = 0;
    for &(_, paint) in found {
        let is_followed = followed_swatch(doc, paint, index).is_some();
        if !is_followed && transforms::is_driven(doc.graph(), SocketRef::new(paint, index)) {
            continue;
        }
        // The paints at a place are of one kind: an input the first lacks, they all lack.
        let current = shown(doc, paint, index).ok_or(OpError::WrongKind(paint))?;
        let Some(value) = edit(&current) else {
            continue;
        };
        if is_followed {
            free_color(doc, paint, index)?;
        }
        set_input(doc, paint, index, value)?;
        set += 1;
    }
    Ok(set)
}

/// Makes color input `index` of the paints at `place` in `targets` follow swatch `id`, as one
/// step; an input another link drives keeps its link. Returns how many follow it.
///
/// # Errors
///
/// When the lead does not exist ([`OpError::NoNode`]), is no path object or holds no paint
/// there ([`OpError::WrongKind`]), the document holds no such swatch, the input takes no color,
/// or an edit fails; nothing changes then.
pub fn follow_swatch_at(
    doc: &mut Document,
    targets: &PaintTargets<'_>,
    place: PaintPlace,
    index: usize,
    id: SwatchId,
) -> Result<usize, OpError> {
    let found = peers(doc, targets, place)?;
    transaction(doc, "Follow swatch", |doc| {
        let mut followed = 0;
        for &(_, paint) in &found {
            let is_driven = transforms::is_driven(doc.graph(), SocketRef::new(paint, index));
            if is_driven && followed_swatch(doc, paint, index).is_none() {
                continue;
            }
            follow_swatch(doc, paint, index, id)?;
            followed += 1;
        }
        Ok(followed)
    })
}

/// Frees color input `index` of the paints at `place` in `targets` from the swatches they
/// follow, as one step: each keeps the color it showed ([`free_color`]). Returns how many it
/// freed.
///
/// # Errors
///
/// When the lead does not exist ([`OpError::NoNode`]), is no path object or holds no paint
/// there ([`OpError::WrongKind`]), or an edit fails; nothing changes then.
pub fn free_colors_at(
    doc: &mut Document,
    targets: &PaintTargets<'_>,
    place: PaintPlace,
    index: usize,
) -> Result<usize, OpError> {
    let found = peers(doc, targets, place)?;
    transaction(doc, "Free color", |doc| {
        let mut freed = 0;
        for &(_, paint) in &found {
            if followed_swatch(doc, paint, index).is_some() {
                free_color(doc, paint, index)?;
                freed += 1;
            }
        }
        Ok(freed)
    })
}

/// Adds a paint `paint` on top of the paints of each path object of `targets`, as one step:
/// each a node of its own. Returns their place, the top of their family.
///
/// # Errors
///
/// When the lead does not exist or is no path object, or an edit fails; nothing changes then.
pub fn add_paints(
    doc: &mut Document,
    targets: &PaintTargets<'_>,
    paint: NewPaint,
) -> Result<PaintPlace, OpError> {
    check_path_object(doc, targets.lead)?;
    let (kind, output, family, label) = paint.parts();
    let objects: Vec<NodeId> = targets.each(doc).collect();
    transaction(doc, label, |doc| {
        for object in objects {
            let paint = add(doc, kind)?;
            link(
                doc,
                SocketRef::new(paint, output),
                SocketRef::new(object, path_object::PAINTS.index()),
                None,
                None,
            )?;
        }
        Ok(PaintPlace { family, rank: 0 })
    })
}

/// Removes the paints at `place` in `targets` from their objects, as one step: each node, or
/// only its link at that place when it feeds something else too. Returns how many it removed.
///
/// # Errors
///
/// When the lead does not exist ([`OpError::NoNode`]), is no path object or holds no paint
/// there ([`OpError::WrongKind`]), or an edit fails; nothing changes then.
pub fn remove_paints_at(
    doc: &mut Document,
    targets: &PaintTargets<'_>,
    place: PaintPlace,
) -> Result<usize, OpError> {
    let found = peers(doc, targets, place)?;
    transaction(doc, "Remove paint", |doc| {
        let mut removed = 0;
        for &(object, paint) in &found {
            let Some((_, id, held)) = link_at(doc, object, place) else {
                continue;
            };
            if held != paint {
                continue;
            }
            let graph = doc.graph();
            let uses = (graph.links_of(paint))
                .filter(|link| link.from.node == paint)
                .count();
            doc.apply(if uses > 1 {
                Edit::Unlink(id)
            } else {
                Edit::RemoveNode(paint)
            })?;
            removed += 1;
        }
        Ok(removed)
    })
}

/// Mutes the paints at `place` in `targets`, or paints them again, as one step; those already
/// so stay. Returns how many nodes changed, a paint two objects share counting once.
///
/// # Errors
///
/// When the lead does not exist ([`OpError::NoNode`]), is no path object or holds no paint
/// there ([`OpError::WrongKind`]), or an edit fails; nothing changes then.
pub fn mute_paints_at(
    doc: &mut Document,
    targets: &PaintTargets<'_>,
    place: PaintPlace,
    muted: bool,
) -> Result<usize, OpError> {
    let found = peers(doc, targets, place)?;
    let label = if muted { "Mute" } else { "Unmute" };
    transaction(doc, label, |doc| {
        let mut changed = 0;
        for &(_, node) in &found {
            let is_muted = doc.graph().node(node).is_some_and(crate::Node::is_muted);
            if is_muted != muted {
                doc.apply(Edit::Mute { node, muted })?;
                changed += 1;
            }
        }
        Ok(changed)
    })
}

/// Moves the paints at `place` in `targets` to row `row` of their family, as one step: the
/// family's paints listed once each, at their top place, top first, as a rail shows them. The
/// rows take the top places in their new order, a paint's lower places and the other family
/// keeping theirs. An object holding fewer rows moves its own to the bottom of them. Returns
/// how many moved.
///
/// # Errors
///
/// When the lead does not exist ([`OpError::NoNode`]), is no path object or holds no paint
/// there ([`OpError::WrongKind`]), or an edit fails; nothing changes then.
pub fn move_paints_at(
    doc: &mut Document,
    targets: &PaintTargets<'_>,
    place: PaintPlace,
    row: usize,
) -> Result<usize, OpError> {
    let found = peers(doc, targets, place)?;
    transaction(doc, "Move paint", |doc| {
        let mut moved = 0;
        for &(object, paint) in &found {
            if let Some(order) = moved_order(doc, object, (paint, place), row) {
                order_paints(doc, object, &order)?;
                moved += 1;
            }
        }
        Ok(moved)
    })
}

/// The order of `object`'s paints, bottom first, once `paint` at `place` goes to row `row` of
/// its family ([`move_paints_at`]). `None` when it stays, or is no longer at `place`.
fn moved_order(
    doc: &Document,
    object: NodeId,
    (paint, place): (NodeId, PaintPlace),
    row: usize,
) -> Option<Vec<NodeId>> {
    if paint_at(doc, object, place) != Some(paint) {
        return None;
    }
    let graph = doc.graph();
    let socket = SocketRef::new(object, path_object::PAINTS.index());
    let mut order: Vec<NodeId> = (graph.links_into(socket).iter())
        .map(|&id| graph.link_of(id).map(|link| link.from.node))
        .collect::<Option<_>>()?;
    // The rows, top first, each at its top place.
    let mut rows: Vec<NodeId> = Vec::new();
    let mut tops: Vec<usize> = Vec::new();
    for (position, _, held) in family_links(doc, object, place.family).rev() {
        if !rows.contains(&held) {
            rows.push(held);
            tops.push(position);
        }
    }
    let from = rows.iter().position(|&held| held == paint)?;
    let moving = rows.remove(from);
    let to = row.min(rows.len());
    if to == from {
        return None;
    }
    rows.insert(to, moving);
    for (&slot, held) in tops.iter().zip(rows) {
        order[slot] = held;
    }
    Some(order)
}

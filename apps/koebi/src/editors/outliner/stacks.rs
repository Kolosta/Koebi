//! Dragging rows in Layers mode: objects move in and between the graph's stacks, as Affinity's
//! Layers panel moves layers ([`ops::move_to_stack`]). Each drop is one undo step.
//!
//! - **At a row's edges**, the objects dragged go into the stack that row lies in, above it or
//!   below it: their own stack, another group's or another page's. Rows show top first: before a
//!   row is above it.
//! - **On the middle of a page's, a group's or a stack's row**, they go into its stack, at the
//!   top. On another row's middle they go nowhere: clips and masks come there.
//! - **Beside what an object holds** (its paints, its marks, its linked data), they go below
//!   the object: nothing lies among those.
//! - They keep their order, top first as their rows show; a group carries what it holds. Where
//!   the move would loop is refused before the drop, as the move refuses it: into a stack one of
//!   them draws from (an instance into what it shows), or under itself (into a group parented to
//!   it). A group never goes inside itself: the list refuses places inside the rows dragged.
//! - A drop that leaves every layer where it lies changes nothing, no undo step: a row dragged
//!   back to where it lay goes home.
//!
//! What the rows dragged move is worked out once a drag ([`Moving`]); where they go is asked
//! every frame of it, and allocates nothing.

use koebi_doc::ops::StackPlace;
use koebi_doc::{Document, NodeId, Session, ops, transforms};
use koebi_i18n::n_;
use koebi_ui::{DropPlace, Landing};

use super::rows::{Kind, Rows, Target};

/// What the rows dragged move, worked out once a drag: again when the rows dragged or the
/// document change, or once the rows are built again ([`Moving::forget`]).
#[derive(Clone, Debug, Default)]
pub(super) struct Moving {
    /// The rows dragged it was worked out for.
    keys: Vec<u64>,
    /// The document revision it was worked out at; `None` once forgotten.
    revision: Option<u64>,
    /// The objects that move, bottom first, each once: those of the rows dragged that no group
    /// among them holds.
    objects: Vec<NodeId>,
    /// The same, sorted.
    sorted: Vec<NodeId>,
    /// The stacks they draw from, sorted ([`ops::stacks_feeding`]): they may not go there.
    feeding: Vec<NodeId>,
    /// Whether one of them is not in exactly one stack: they go nowhere.
    stray: bool,
}

impl Moving {
    /// Works it out for the rows `dragged` of `rows`, unless it was for them already.
    fn update(&mut self, rows: &Rows, document: &Document, dragged: &[u64]) {
        let revision = document.revision();
        if self.revision == Some(revision) && self.keys == dragged {
            return;
        }
        self.revision = Some(revision);
        self.keys.clear();
        self.keys.extend_from_slice(dragged);
        self.objects.clear();
        self.sorted.clear();
        // Bottom first, each once: at its lowest row, the first met from the bottom.
        for key in dragged.iter().rev() {
            let Some(Target::Object(object)) = rows.of(*key).map(|row| row.target) else {
                continue;
            };
            if let Err(at) = self.sorted.binary_search(&object) {
                self.sorted.insert(at, object);
                self.objects.push(object);
            }
        }
        // Those a group among them holds go with it.
        let (graph, all) = (document.graph(), &self.sorted);
        self.objects.retain(|&object| {
            !transforms::groups(graph, object).any(|group| all.binary_search(&group).is_ok())
        });
        self.sorted.clear();
        self.sorted.extend_from_slice(&self.objects);
        self.sorted.sort_unstable();
        self.stray = self
            .objects
            .iter()
            .any(|&object| ops::entry_of(document, object).is_none());
        self.feeding = ops::stacks_feeding(document, &self.objects);
    }

    /// Forgets what it worked out: the rows were built again.
    pub(super) fn forget(&mut self) {
        self.revision = None;
    }

    /// Whether `node` is one of the objects that move.
    fn moves(&self, node: NodeId) -> bool {
        self.sorted.binary_search(&node).is_ok()
    }

    /// Whether they may go into `stack`: they neither feed it nor would lie under themselves.
    fn may_enter(&self, document: &Document, stack: NodeId) -> bool {
        self.feeding.binary_search(&stack).is_err() && !self.under_themselves(document, stack)
    }

    /// Whether one of them would lie under itself in `stack`: one with no parent of its own,
    /// which would lie under the group the stack is the content of ([`transforms::group_of`]),
    /// lies above that group.
    fn under_themselves(&self, document: &Document, stack: NodeId) -> bool {
        let graph = document.graph();
        let Some(mut up) = transforms::group_drawing(graph, stack) else {
            return false;
        };
        // A loop kept already is found as Brent finds one, as `transforms::page_of` does.
        let (mut mark, mut steps, mut power) = (up, 0_u32, 1_u32);
        loop {
            if self.moves(up) && transforms::parent(graph, up).is_none() {
                return true;
            }
            let Some(next) = transforms::above(graph, up) else {
                return false;
            };
            if next == mark {
                return false;
            }
            up = next;
            steps += 1;
            if steps == power {
                (mark, steps, power) = (up, 0, power.saturating_mul(2));
            }
        }
    }
}

/// Whether the row of key `key` drags: an object's.
pub(super) fn can_drag(rows: &Rows, key: u64) -> bool {
    rows.of(key)
        .is_some_and(|row| matches!(row.target, Target::Object(_)))
}

/// The stack the row at `index` holds: a page's, a group's, or the Merge it shows; `None` for
/// another row, or a content that is no Merge.
fn held_stack(rows: &Rows, document: &Document, index: usize) -> Option<NodeId> {
    let row = rows.rows().get(index)?;
    match (row.target, row.kind) {
        (Target::Page(holder), _) | (Target::Object(holder), Kind::Group) => {
            ops::stack_in(document, holder)
        }
        (Target::Layer(stack), Kind::Stack) => Some(stack),
        _ => None,
    }
}

/// The node the row at `index` shows in its stack: an object's, a layer's.
fn layer_of(rows: &Rows, index: usize) -> Option<NodeId> {
    match rows.rows().get(index)?.target {
        Target::Object(node) | Target::Layer(node) => Some(node),
        _ => None,
    }
}

/// `place`, beside what an object holds, made the place below the object; `None` on its
/// middle.
fn settled(rows: &Rows, place: DropPlace) -> Option<DropPlace> {
    let (DropPlace::Before(key) | DropPlace::After(key) | DropPlace::Into(key)) = place;
    let index = rows.index_of(key)?;
    if rows.rows()[index].target.part().is_none() {
        return Some(place);
    }
    match place {
        DropPlace::Into(_) => None,
        DropPlace::Before(_) | DropPlace::After(_) => {
            let object = rows.object_row(index)?;
            Some(DropPlace::After(rows.rows()[object].key))
        }
    }
}

/// The place in a stack a drop at `place` (settled) asks for.
fn stack_place(rows: &Rows, document: &Document, place: DropPlace) -> Option<StackPlace> {
    let (DropPlace::Before(key) | DropPlace::After(key) | DropPlace::Into(key)) = place;
    let index = rows.index_of(key)?;
    if let DropPlace::Into(_) = place {
        return held_stack(rows, document, index).map(StackPlace::Top);
    }
    let layer = layer_of(rows, index)?;
    let stack = held_stack(rows, document, rows.rows()[index].container as usize)?;
    Some(match place {
        DropPlace::Before(_) => StackPlace::Above { stack, layer },
        _ => StackPlace::Below { stack, layer },
    })
}

/// Where the rows `dragged` go when the pointer points at `place`: there, below an object
/// beside what it holds, or `None` where the move is refused. `moving` keeps what they move
/// from frame to frame.
pub(super) fn place(
    rows: &Rows,
    document: &Document,
    moving: &mut Moving,
    dragged: &[u64],
    place: DropPlace,
) -> Option<DropPlace> {
    moving.update(rows, document, dragged);
    if moving.objects.is_empty() || moving.stray {
        return None;
    }
    let place = settled(rows, place)?;
    let asked = stack_place(rows, document, place)?;
    let beside = match asked {
        StackPlace::Above { layer, .. } | StackPlace::Below { layer, .. } => Some(layer),
        StackPlace::Top(_) => None,
    };
    if beside.is_some_and(|layer| moving.moves(layer)) {
        return None;
    }
    moving.may_enter(document, asked.stack()).then_some(place)
}

/// Where the single row `dragged` shows once dropped at `place` (a place [`place`] gave): into
/// a stack, at its top, above the row of its top layer.
pub(super) fn landing(rows: &Rows, place: DropPlace) -> Landing {
    let DropPlace::Into(key) = place else {
        return Landing::moved(place);
    };
    let Some(at) = rows.index_of(key) else {
        return Landing::moved(place);
    };
    let all = rows.rows();
    let first = all
        .get(at + 1)
        .filter(|row| row.depth == all[at].depth + 1 && row.target.part().is_none());
    Landing::moved(first.map_or(place, |row| DropPlace::Before(row.key)))
}

/// Drops the rows `dragged` at `place` (a place [`place`] gave), in one undo step: their
/// objects go there together, in the order their rows show. A drop leaving every layer where
/// it lies takes no step.
pub(super) fn apply(
    session: &mut Session,
    rows: &Rows,
    moving: &mut Moving,
    dragged: &[u64],
    place: DropPlace,
) {
    let document = session.document();
    moving.update(rows, document, dragged);
    let Some(asked) = stack_place(rows, document, place) else {
        return;
    };
    if moving.objects.is_empty() {
        return;
    }
    let objects = &moving.objects;
    let done = session.run(n_!("Move in Stack"), |document| {
        ops::move_to_stack(document, objects, asked)
    });
    if let Err(error) = done {
        koebi_core::warn!("the rows could not be dropped: {error:?}");
    }
}

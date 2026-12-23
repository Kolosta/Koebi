//! Dragging rows in Layers mode: objects move in and between the graph's stacks, as Affinity's
//! Layers panel moves layers ([`ops::move_to_stack`]), and clip inside and mask other objects
//! ([ADR 0028], *Masks and clips*). Each drop is one undo step.
//!
//! - **At a row's edges**, the objects dragged go into the stack that row lies in, above it or
//!   below it: their own stack, another group's, another page's, what another object clips.
//!   Rows show top first: before a row is above it. Masks among them are released first.
//! - **On the middle of a page's, a group's or a stack's row**, they go into its stack, at the
//!   top; on the middle of another object's row, they clip inside it, at the top of what it
//!   clips ([`ops::clip_inside`]).
//! - **Onto an object's preview**, they mask it, after its masks ([`ops::use_as_mask`]); at the
//!   edges of one of its masks' rows too: masks multiply, their order changes nothing.
//! - **Beside what an object holds** (its paints, its marks, its linked data), they go below
//!   the object: nothing lies among those. On their middle they go nowhere.
//! - They keep their order, top first as their rows show; an object carries what it holds (a
//!   group its stack, another what it clips, both their masks). Where the drop would loop is
//!   refused before it, as the operations refuse it: into a stack one of them draws from (an
//!   instance into what it shows), inside or onto an object one of them draws from (what it
//!   holds), or under itself (into a group parented to it). A row never goes inside itself:
//!   the list refuses places inside the rows dragged.
//! - A drop that leaves every layer where it lies changes nothing, no undo step: a row dragged
//!   back to where it lay goes home, and so do masks dropped onto what they mask already.
//!
//! What the rows dragged move is worked out once a drag ([`Moving`]); where they go is asked
//! every frame of it, and allocates nothing.
//!
//! [ADR 0028]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0028-document-as-a-typed-node-graph.md

use koebi_doc::ops::{Held, StackPlace};
use koebi_doc::{Document, NodeId, Session, ops, transforms};
use koebi_i18n::n_;
use koebi_ui::{DropPlace, Landing};

use super::rows::{Badge, Kind, Rows, Target};

/// What the rows dragged move, worked out once a drag: again when the rows dragged or the
/// document change, or once the rows are built again ([`Moving::forget`]).
#[derive(Clone, Debug, Default)]
pub(super) struct Moving {
    /// The rows dragged it was worked out for.
    keys: Vec<u64>,
    /// The document revision it was worked out at; `None` once forgotten.
    revision: Option<u64>,
    /// The objects that move, bottom first, each once: those of the rows dragged that no
    /// object among them holds.
    objects: Vec<NodeId>,
    /// The same, sorted.
    sorted: Vec<NodeId>,
    /// The nodes they draw from, sorted, themselves among them ([`ops::feeding`]): they may
    /// not go into a stack among them, nor clip inside or mask an object among them.
    feeding: Vec<NodeId>,
    /// Whether one of them is neither in exactly one stack nor a mask: they go nowhere.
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
        // Those an object among them holds go with it.
        let (graph, all) = (document.graph(), &self.sorted);
        self.objects.retain(|&object| {
            !transforms::holders(graph, object).any(|holder| all.binary_search(&holder).is_ok())
        });
        self.sorted.clear();
        self.sorted.extend_from_slice(&self.objects);
        self.sorted.sort_unstable();
        self.stray = self.objects.iter().any(|&object| {
            ops::entry_of(document, object).is_none()
                && !matches!(ops::held(document, object), Some(Held::Mask(_)))
        });
        self.feeding = ops::feeding(document, &self.objects);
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
        self.feeding.binary_search(&stack).is_err()
            && transforms::stack_holder(document.graph(), stack)
                .is_none_or(|holder| !self.under_themselves(document, holder))
    }

    /// Whether they may clip inside or mask `host`: it is none of them, none of them draws from
    /// it, and none would lie under itself.
    fn may_hold(&self, document: &Document, host: NodeId) -> bool {
        self.feeding.binary_search(&host).is_err() && !self.under_themselves(document, host)
    }

    /// Whether one of them would lie under itself held by `holder`: one with no parent of its
    /// own, which would lie under `holder` ([`transforms::holder`]), lies above it.
    fn under_themselves(&self, document: &Document, holder: NodeId) -> bool {
        let graph = document.graph();
        let mut up = holder;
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

    /// Whether every one of them masks `target` already.
    fn all_mask(&self, document: &Document, target: NodeId) -> bool {
        self.objects
            .iter()
            .all(|&object| ops::held(document, object) == Some(Held::Mask(target)))
    }
}

/// What a drop does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drop {
    /// The objects go there in a stack.
    Stack(StackPlace),
    /// They clip inside this object.
    Clip(NodeId),
    /// They mask this object.
    Mask(NodeId),
}

/// Whether the row of key `key` drags: an object's.
pub(super) fn can_drag(rows: &Rows, key: u64) -> bool {
    rows.of(key)
        .is_some_and(|row| matches!(row.target, Target::Object(_)))
}

/// The stack the row at `index` holds: a page's, a group's, what an object clips, or the Merge
/// it shows; `None` for another row, or a content that is no Merge.
fn held_stack(rows: &Rows, document: &Document, index: usize) -> Option<NodeId> {
    let row = rows.rows().get(index)?;
    match (row.target, row.kind) {
        (Target::Page(holder), _) | (Target::Object(holder), Kind::Group) => {
            ops::stack_in(document, holder)
        }
        (Target::Object(host), _) => ops::clip_stack(document, host),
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

/// `place` made the place it means: beside a mask, onto the preview of what it masks; beside
/// what an object holds, below the object; `None` on the middle of what an object holds.
fn settled(rows: &Rows, place: DropPlace) -> Option<DropPlace> {
    let index = rows.index_of(place.row())?;
    let row = rows.rows()[index];
    let beside = matches!(place, DropPlace::Before(_) | DropPlace::After(_));
    if beside && row.badge == Some(Badge::Mask) {
        let masked = rows.at(row.container)?;
        return matches!(masked.target, Target::Object(_))
            .then_some(DropPlace::OnPreview(masked.key));
    }
    if row.target.part().is_none() {
        return Some(place);
    }
    if beside {
        let object = rows.object_row(index)?;
        return Some(DropPlace::After(rows.rows()[object].key));
    }
    None
}

/// What a drop at `place` (settled) does.
fn action(rows: &Rows, document: &Document, place: DropPlace) -> Option<Drop> {
    let index = rows.index_of(place.row())?;
    let row = rows.rows()[index];
    match place {
        DropPlace::OnPreview(_) => match row.target {
            Target::Object(target) => Some(Drop::Mask(target)),
            _ => None,
        },
        DropPlace::Into(_) => match (row.target, row.kind) {
            (Target::Object(host), kind) if kind != Kind::Group => Some(Drop::Clip(host)),
            _ => held_stack(rows, document, index).map(|stack| Drop::Stack(StackPlace::Top(stack))),
        },
        DropPlace::Before(_) | DropPlace::After(_) => {
            let layer = layer_of(rows, index)?;
            let stack = held_stack(rows, document, row.container as usize)?;
            Some(Drop::Stack(match place {
                DropPlace::Before(_) => StackPlace::Above { stack, layer },
                _ => StackPlace::Below { stack, layer },
            }))
        }
    }
}

/// Where the rows `dragged` go when the pointer points at `place`: there, onto what a mask
/// masks beside it, below an object beside what it holds, or `None` where the drop is refused.
/// `moving` keeps what they move from frame to frame.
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
    let allowed = match action(rows, document, place)? {
        Drop::Stack(asked) => {
            let beside = match asked {
                StackPlace::Above { layer, .. } | StackPlace::Below { layer, .. } => Some(layer),
                StackPlace::Top(_) => None,
            };
            !beside.is_some_and(|layer| moving.moves(layer))
                && moving.may_enter(document, asked.stack())
        }
        Drop::Clip(host) | Drop::Mask(host) => moving.may_hold(document, host),
    };
    allowed.then_some(place)
}

/// Where the single row `dragged` shows once dropped at `place` (a place [`place`] gave): into
/// a stack or what an object clips, at the top; onto a preview, after the masks there.
pub(super) fn landing(rows: &Rows, place: DropPlace) -> Landing {
    let (DropPlace::Into(key) | DropPlace::OnPreview(key)) = place else {
        return Landing::moved(place);
    };
    let Some(at) = rows.index_of(key) else {
        return Landing::moved(place);
    };
    // Above its first row under it that is no mask: the top layer, else what it draws itself.
    let all = rows.rows();
    let depth = all[at].depth;
    let first = all[at + 1..]
        .iter()
        .take_while(|row| row.depth > depth)
        .find(|row| row.depth == depth + 1 && row.badge != Some(Badge::Mask));
    Landing::moved(first.map_or(DropPlace::Into(key), |row| DropPlace::Before(row.key)))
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
    let Some(drop) = action(rows, document, place) else {
        return;
    };
    let home = matches!(drop, Drop::Mask(target) if moving.all_mask(document, target));
    if moving.objects.is_empty() || home {
        return;
    }
    let objects = &moving.objects;
    let done = match drop {
        Drop::Stack(asked) => {
            let masks: Vec<NodeId> = objects
                .iter()
                .copied()
                .filter(|&object| matches!(ops::held(document, object), Some(Held::Mask(_))))
                .collect();
            session.run(n_!("Move in Stack"), |document| {
                ops::release(document, &masks)?;
                ops::move_to_stack(document, objects, asked)
            })
        }
        Drop::Clip(host) => session.run(n_!("Clip Inside"), |document| {
            ops::clip_inside(document, objects, host)
        }),
        Drop::Mask(target) => session.run(n_!("Use as Mask"), |document| {
            ops::use_as_mask(document, objects, target)
        }),
    };
    if let Err(error) = done {
        koebi_core::warn!("the rows could not be dropped: {error:?}");
    }
}

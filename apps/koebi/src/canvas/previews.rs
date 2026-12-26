//! Previews of objects and vignettes of paints for the rows that show them (an Outliner's
//! Layers mode, a Properties editor's rails), and what the sockets of the Node Graph's nodes
//! give (ADR 0037): each row or node in sight asks for its own while the interface is built
//! ([`Previews::show`], [`Previews::inspect`]), the window's document gives what those asked
//! for show ([`Previews::programs`]), and the window's GPU draws the pictures that changed
//! into cells of one atlas, one image of its renderer ([`PreviewAtlas`]).
//!
//! - **Only what changed is drawn:** a cell keeps the revision of the program it shows, and a
//!   steady frame draws nothing. A row seen for the first time shows its icon until the frame
//!   after its cell is drawn.
//! - **Only what is in sight:** a cell no row or node asked for in a frame is given back.
//! - **Only pictures take a place:** a cell has a place in the atlas while the document gives
//!   it a picture; a value, or a picture of nothing, takes none.
//! - **Named by what they show:** a row's node, or a socket of a node in the scope of the uses
//!   of node groups an editor entered: a node inside a group never takes the cell of a node of
//!   another graph with the same id.
//! - **Values:** a socket that gives a value rather than a picture shows it from the frame
//!   after it is asked for, as a picture does; when it changes, or when what the socket gives
//!   first shows, the window draws again ([`Previews::take_changed`]).
//! - **One atlas, one draw:** its cells are as wide and as tall as the largest preview rows ask
//!   for, and each preview lies in its cell's top left corner at the size its rows ask for:
//!   rows of several heights in a window share the atlas, a node shown at two sizes having a
//!   cell for each, the last one's picture showing until the new one is drawn. An atlas too
//!   small for the cells asked for, or whose cells are no longer the largest size asked for,
//!   is made anew, and they are drawn into it while the frame still shows the old one, given
//!   back the frame after.
//! - **Drawn apart, then copied:** the canvas draws a preview into a target of its size, one
//!   for each size asked for, fitting the bounds of what its node draws a pixel inside each
//!   side, and the target is copied into the preview's cell. A new atlas is cleared first.
//! - **Never fatal:** a preview that cannot be drawn, or an atlas that cannot be made, is
//!   logged and leaves its rows their icons; neither is tried again until what it shows, or
//!   the atlas asked for, changes.

use std::sync::Arc;

use koebi_core::{Extent, LinearRgba, Rect, Vec2};
use koebi_doc::eval::{Inspected, Inspection, Previewer, Program};
use koebi_doc::{NodeId, Value};
use koebi_render::ImageId;
use koebi_ui::ItemPreview;

/// The widest and tallest an atlas grows, in physical pixels: 32 MiB of texels at most.
const MAX_SIDE: u32 = 2048;
/// The largest cell, in physical pixels: rows are never that tall, nor nodes' pictures.
pub(crate) const MAX_CELL: u32 = 512;
/// The fewest cells an atlas holds.
const MIN_CELLS: u32 = 16;

/// The previews the rows and nodes of one window ask for, frame after frame, and where the
/// atlas shows each. Its storage stays.
#[derive(Clone, Debug, Default)]
pub(crate) struct Previews {
    /// The size of every cell of the atlas, in physical pixels: the widest and tallest
    /// preview asked for.
    extent: Extent,
    cells: Vec<Cell>,
    /// How the atlas lays out its cells, once the GPU made it.
    atlas: Option<Layout>,
    /// Whether a cell shows otherwise than the frame showed ([`Self::take_changed`]).
    is_changed: bool,
}

/// What a cell shows.
#[derive(Clone, Debug, PartialEq)]
enum Subject {
    /// A row's node: an object's preview, or a paint's vignette.
    Node(NodeId),
    /// What `socket` of `node` gives in the scope of `uses`, an outline filled with `color`
    /// ([`koebi_doc::eval::Previewer::inspect`]).
    Socket {
        uses: Vec<NodeId>,
        node: NodeId,
        socket: Inspected,
        color: LinearRgba,
    },
}

/// What a cell is asked to show, borrowed: what the document gives it ([`Previews::programs`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Asked<'a> {
    /// A row's node: an object's preview, or a paint's vignette.
    Node(NodeId),
    /// What `socket` of `node` gives in the scope of `uses`, an outline filled with `color`.
    Socket {
        uses: &'a [NodeId],
        node: NodeId,
        socket: Inspected,
        color: LinearRgba,
    },
}

impl Subject {
    /// What it asks for.
    fn asked(&self) -> Asked<'_> {
        match self {
            Self::Node(node) => Asked::Node(*node),
            Self::Socket {
                uses,
                node,
                socket,
                color,
            } => Asked::Socket {
                uses,
                node: *node,
                socket: *socket,
                color: *color,
            },
        }
    }

    /// The subject `asked` names, its uses copied.
    fn of(asked: Asked<'_>) -> Self {
        match asked {
            Asked::Node(node) => Self::Node(node),
            Asked::Socket {
                uses,
                node,
                socket,
                color,
            } => Self::Socket {
                uses: uses.to_vec(),
                node,
                socket,
                color,
            },
        }
    }
}

/// What a socket gives, as its cell shows it ([`Previews::inspect`]).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Showing {
    /// Its picture: once drawn, or until then its picture at the last size asked for.
    Picture(ItemPreview),
    /// A picture not drawn yet, or a picture of nothing.
    Blank,
    /// A value.
    Value(Value),
    /// Nothing: nothing enters it, the link is invalid, or the output gives nothing.
    Nothing,
    /// Not known yet: the document says from the next frame.
    Pending,
}

/// One preview at one size: an object's, a paint's vignette, or what a socket gives.
#[derive(Clone, Debug)]
struct Cell {
    subject: Subject,
    /// The size asked for, in physical pixels.
    extent: Extent,
    /// Its place in the atlas, while the document gives it a picture.
    slot: Option<u32>,
    /// Whether a row or a node asked for it this frame.
    wanted: bool,
    /// What it shows this frame, as the document evaluates it: a picture's program, or for a
    /// socket a value, a picture of nothing or nothing; `None` until the document gave it.
    shown: Option<Inspection>,
    /// The revision of the program its cell was drawn for, or found to draw nothing for.
    drawn: Option<u64>,
    /// Whether its cell holds a picture: not before it is drawn, nor when there is nothing
    /// to fit or its drawing failed.
    pictured: bool,
}

impl Cell {
    /// Forgets what its cell holds: it is drawn again.
    const fn forget(&mut self) {
        self.drawn = None;
        self.pictured = false;
    }

    /// The program it draws, if any.
    const fn program(&self) -> Option<&Arc<Program>> {
        match &self.shown {
            Some(Inspection::Picture(program)) => Some(program),
            Some(Inspection::Empty | Inspection::Value(_) | Inspection::Nothing) | None => None,
        }
    }
}

/// What the document gives a cell asked for `asked` through `previewer`: an object's preview
/// or a paint's vignette for a row's node, what a socket gives for a node's.
pub(crate) fn give(previewer: &mut Previewer<'_>, asked: Asked<'_>) -> Inspection {
    match asked {
        Asked::Node(node) => (previewer.preview(node))
            .or_else(|| previewer.vignette(node))
            .map_or(Inspection::Empty, Inspection::Picture),
        Asked::Socket {
            uses,
            node,
            socket,
            color,
        } => previewer.inspect(uses, node, socket, color),
    }
}

/// What gives the cells of rows' nodes `program`'s, and the others nothing: what the tests of
/// rows give [`Previews::programs`].
#[cfg(test)]
pub(crate) fn rows(
    mut program: impl FnMut(NodeId) -> Option<Arc<Program>>,
) -> impl FnMut(Asked<'_>) -> Inspection {
    move |asked| match asked {
        Asked::Node(node) => program(node).map_or(Inspection::Empty, Inspection::Picture),
        Asked::Socket { .. } => Inspection::Nothing,
    }
}

/// Whether `last` (`None` before the document gave anything) and `next` show alike where the
/// interface reads them: the same value, nothing both times, or a picture (the atlas says
/// when one appears or goes) where a picture or none was shown, as before anything was given.
fn shows_alike(last: Option<&Inspection>, next: &Inspection) -> bool {
    match (last, next) {
        (Some(Inspection::Value(last)), Inspection::Value(next)) => is_same_value(last, next),
        (
            None | Some(Inspection::Picture(_) | Inspection::Empty),
            Inspection::Picture(_) | Inspection::Empty,
        )
        | (Some(Inspection::Nothing), Inspection::Nothing) => true,
        _ => false,
    }
}

/// Whether `last` and `next` are the same value, bit for bit: a number that is not one (NaN)
/// is the same as itself, or a socket giving one would draw the window again every frame.
fn is_same_value(last: &Value, next: &Value) -> bool {
    fn bits<const N: usize>(values: [f64; N]) -> [u64; N] {
        values.map(f64::to_bits)
    }
    match (last, next) {
        (Value::Float(last), Value::Float(next)) => last.to_bits() == next.to_bits(),
        (Value::Vector(last), Value::Vector(next)) => {
            bits([last.x, last.y]) == bits([next.x, next.y])
        }
        (Value::Color(last), Value::Color(next)) => {
            let bits = |color: &LinearRgba| [color.r, color.g, color.b, color.a].map(f32::to_bits);
            bits(last) == bits(next)
        }
        (Value::Transform(last), Value::Transform(next)) => {
            bits(last.coefficients) == bits(next.coefficients)
        }
        _ => last == next,
    }
}

/// How an atlas lays out its cells: row by row, `columns` to a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Layout {
    image: ImageId,
    columns: u32,
    rows: u32,
    cell: Extent,
}

impl Layout {
    /// The columns and rows of cells of `cell` an atlas made for `needed` of them has: room
    /// for the next power of two of them, 16 at least, in a square, within [`MAX_SIDE`].
    fn holding(needed: u32, cell: Extent) -> (u32, u32) {
        let capacity = needed.next_power_of_two().max(MIN_CELLS);
        let side = capacity.isqrt() + u32::from(capacity.isqrt().pow(2) < capacity);
        let columns = side.min((MAX_SIDE / cell.width.max(1)).max(1));
        let rows = capacity
            .div_ceil(columns)
            .min((MAX_SIDE / cell.height.max(1)).max(1));
        (columns, rows)
    }

    fn capacity(self) -> u32 {
        self.columns * self.rows
    }

    /// The size of the atlas.
    fn extent(self) -> Extent {
        Extent::new(self.columns * self.cell.width, self.rows * self.cell.height)
    }

    /// Where `slot`'s top-left texel lies.
    fn origin(self, slot: u32) -> [u32; 2] {
        [
            slot % self.columns * self.cell.width,
            slot / self.columns * self.cell.height,
        ]
    }

    /// Whether its cells have room for a preview of `extent`.
    const fn holds(self, extent: Extent) -> bool {
        extent.width <= self.cell.width && extent.height <= self.cell.height
    }

    /// The part of the atlas a preview of `extent` in `slot` shows, in its normalized
    /// coordinates: its cell's top left corner.
    #[allow(
        clippy::cast_precision_loss,
        reason = "texels of an atlas, at most 4096"
    )]
    fn uv(self, slot: u32, shown: Extent) -> Rect {
        let extent = self.extent();
        let [x, y] = self.origin(slot);
        let size = [extent.width as f32, extent.height as f32];
        let min = Vec2::new(x as f32 / size[0], y as f32 / size[1]);
        let max = Vec2::new(
            (x + shown.width) as f32 / size[0],
            (y + shown.height) as f32 / size[1],
        );
        Rect::from_min_max(min, max)
    }
}

impl Previews {
    /// Starts a frame: no preview is asked for yet.
    pub(crate) fn begin_frame(&mut self) {
        for cell in &mut self.cells {
            cell.wanted = false;
        }
    }

    /// Asks for `node`'s preview, `extent` physical pixels; returns the image showing it,
    /// once drawn. A node asked for at another size has a cell of its own at that size, its
    /// cell at the last size showing until it is drawn.
    pub(crate) fn show(&mut self, node: NodeId, extent: Extent) -> Option<ItemPreview> {
        let at = self.wanted(Asked::Node(node), extent)?;
        self.picture(at)
    }

    /// Asks for what `socket` of `node` gives in the scope of `uses` (the uses of node groups
    /// an editor entered, outermost first), a picture `extent` physical pixels, an outline
    /// filled with `color`; returns what its cell shows: from the frame after it is asked for.
    pub(crate) fn inspect(
        &mut self,
        (uses, node, socket): (&[NodeId], NodeId, Inspected),
        extent: Extent,
        color: LinearRgba,
    ) -> Showing {
        let asked = Asked::Socket {
            uses,
            node,
            socket,
            color,
        };
        let Some(at) = self.wanted(asked, extent) else {
            return Showing::Nothing;
        };
        let otherwise = match &self.cells[at].shown {
            Some(Inspection::Picture(_)) => Showing::Blank,
            Some(Inspection::Empty) => return Showing::Blank,
            Some(Inspection::Value(value)) => return Showing::Value(value.clone()),
            Some(Inspection::Nothing) => return Showing::Nothing,
            // Not given yet: its picture at the last size, if it had one.
            None => Showing::Pending,
        };
        self.picture(at).map_or(otherwise, Showing::Picture)
    }

    /// The cell of `asked` at `extent`, made when it has none, wanted this frame; `None` for
    /// a size no cell takes.
    fn wanted(&mut self, asked: Asked<'_>, extent: Extent) -> Option<usize> {
        if extent.is_empty() || extent.width > MAX_CELL || extent.height > MAX_CELL {
            return None;
        }
        let found = (self.cells.iter())
            .position(|cell| cell.extent == extent && cell.subject.asked() == asked);
        let at = found.unwrap_or_else(|| {
            self.cells.push(Cell {
                subject: Subject::of(asked),
                extent,
                slot: None,
                wanted: false,
                shown: None,
                drawn: None,
                pictured: false,
            });
            self.cells.len() - 1
        });
        self.cells[at].wanted = true;
        Some(at)
    }

    /// The image showing the cell at `at`, once drawn; until then, that of a cell drawn before
    /// for the same subject at another size of the same shape, kept the while: a node zoomed
    /// in or out, or rows at another scale, show their last picture until the one at their new
    /// size is drawn.
    fn picture(&mut self, at: usize) -> Option<ItemPreview> {
        if let Some(shown) = self.drawn(at) {
            return Some(shown);
        }
        let Cell {
            subject, extent, ..
        } = &self.cells[at];
        let is_same_shape = |other: &Cell| {
            other.subject == *subject
                && u64::from(other.extent.width) * u64::from(extent.height)
                    == u64::from(extent.width) * u64::from(other.extent.height)
        };
        let stand_in = (0..self.cells.len()).find(|&other| {
            other != at && is_same_shape(&self.cells[other]) && self.drawn(other).is_some()
        })?;
        self.cells[stand_in].wanted = true;
        self.drawn(stand_in)
    }

    /// The image showing the cell at `at`, if it was drawn.
    fn drawn(&self, at: usize) -> Option<ItemPreview> {
        let cell = &self.cells[at];
        let slot = cell.slot.filter(|_| cell.pictured)?;
        let layout =
            (self.atlas).filter(|layout| layout.holds(cell.extent) && slot < layout.capacity())?;
        Some(ItemPreview {
            image: layout.image,
            uv: layout.uv(slot, cell.extent),
        })
    }

    /// The widest and tallest of the previews kept that take a place in the atlas.
    fn largest(&self) -> Extent {
        let placed = self.cells.iter().filter(|cell| cell.slot.is_some());
        placed.fold(Extent::new(0, 0), |largest, cell| {
            Extent::new(
                largest.width.max(cell.extent.width),
                largest.height.max(cell.extent.height),
            )
        })
    }

    /// Whether a row asked for a preview this frame.
    pub(crate) fn any_wanted(&self) -> bool {
        self.cells.iter().any(|cell| cell.wanted)
    }

    /// Shows every preview asked for this frame from `image`, as if the GPU had drawn them
    /// there: what the tests of the rows showing them see without a GPU. Rows' previews show
    /// whatever the document gave them, sockets' only when it gave a picture.
    #[cfg(test)]
    pub(crate) fn pretend_drawn(&mut self, image: ImageId) {
        for at in 0..self.cells.len() {
            let cell = &self.cells[at];
            let is_pictured = matches!(cell.subject, Subject::Node(_)) || cell.program().is_some();
            if cell.wanted && is_pictured && cell.slot.is_none() {
                self.cells[at].slot = Some(self.free_slot());
            }
        }
        self.extent = self.largest();
        let needed = (self.cells.iter().filter_map(|cell| cell.slot))
            .max()
            .map_or(0, |slot| slot + 1);
        let (columns, rows) = Layout::holding(needed, self.extent);
        self.atlas = Some(Layout {
            image,
            columns,
            rows,
            cell: self.extent,
        });
        for cell in (self.cells.iter_mut()).filter(|cell| cell.wanted && cell.slot.is_some()) {
            cell.drawn = cell.program().map(|program| program.revision());
            cell.pictured = true;
        }
    }

    /// The program the cells of `node` show this frame, as [`Self::programs`] gave it: a row's
    /// node's, or a socket's of `node`.
    #[cfg(test)]
    pub(crate) fn program_of(&self, node: NodeId) -> Option<&Program> {
        let cell = self.cells.iter().find(|cell| match &cell.subject {
            Subject::Node(of) | Subject::Socket { node: of, .. } => *of == node,
        })?;
        cell.program().map(|program| &**program)
    }

    /// The nodes whose previews rows asked for this frame, first asked first.
    #[cfg(test)]
    pub(crate) fn asked(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.cells
            .iter()
            .filter(|cell| cell.wanted)
            .filter_map(|cell| match cell.subject {
                Subject::Node(node) => Some(node),
                Subject::Socket { .. } => None,
            })
    }

    /// What the first cell asked for this frame of a socket of `node` shows, as
    /// [`Self::programs`] gave it.
    #[cfg(test)]
    pub(crate) fn inspection_of(&self, node: NodeId) -> Option<&Inspection> {
        let cell = self.cells.iter().find(|cell| {
            cell.wanted && matches!(cell.subject, Subject::Socket { node: of, .. } if of == node)
        })?;
        cell.shown.as_ref()
    }

    /// The sockets nodes asked for this frame, first asked first: their uses, nodes, sockets
    /// and sizes.
    #[cfg(test)]
    pub(crate) fn sockets_asked(
        &self,
    ) -> impl Iterator<Item = (&[NodeId], NodeId, Inspected, Extent)> + '_ {
        (self.cells.iter())
            .filter(|cell| cell.wanted)
            .filter_map(|cell| match &cell.subject {
                Subject::Node(_) => None,
                Subject::Socket {
                    uses, node, socket, ..
                } => Some((uses.as_slice(), *node, *socket, cell.extent)),
            })
    }

    /// Forgets the previews no row or node asked for this frame, and sets what the others
    /// show, once for each of their sizes: `give` says what the document gives
    /// (`koebi_doc::eval::Previewer`: an object's preview, a paint's vignette, what a socket
    /// gives). A cell given a picture takes the first free place of the atlas; one given none
    /// gives its place back.
    pub(crate) fn programs(&mut self, mut give: impl FnMut(Asked<'_>) -> Inspection) {
        self.cells.retain(|cell| cell.wanted);
        for at in 0..self.cells.len() {
            let is_placing = {
                let cell = &mut self.cells[at];
                let shown = give(cell.subject.asked());
                self.is_changed |= !shows_alike(cell.shown.as_ref(), &shown);
                cell.shown = Some(shown);
                if cell.program().is_none() && cell.slot.take().is_some() {
                    // A picture that went: its row shows its icon again.
                    self.is_changed |= cell.pictured;
                    cell.forget();
                }
                cell.program().is_some() && cell.slot.is_none()
            };
            if is_placing {
                self.cells[at].slot = Some(self.free_slot());
            }
        }
        self.extent = self.largest();
    }

    /// Whether a cell shows otherwise than the frame showed since this was last asked (another
    /// value, nothing where there was something, a picture gone): the window then draws again,
    /// to show it.
    pub(crate) const fn take_changed(&mut self) -> bool {
        core::mem::replace(&mut self.is_changed, false)
    }

    /// The first place of the atlas no preview holds.
    fn free_slot(&self) -> u32 {
        let mut slot = 0;
        while self.cells.iter().any(|cell| cell.slot == Some(slot)) {
            slot += 1;
        }
        slot
    }
}

mod atlas;

pub(crate) use atlas::PreviewAtlas;

#[cfg(test)]
mod tests;

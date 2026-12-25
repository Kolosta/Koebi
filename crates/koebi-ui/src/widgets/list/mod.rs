//! Lists and trees: one component for every list of the application (outliner, layers, color
//! usage, messages), with every behaviour optional ([`ListOptions`]).
//!
//! The application gives its rows in display order, depth first: a row is the parent of the
//! deeper rows that follow it. Rows are identified by the application's own stable keys, so
//! that folding and selection survive edits. [`ListState`] keeps what outlives a frame: the
//! folded rows and their animations, the selection and the active row, the drag in progress
//! and the scroll position.
//!
//! - **Rows**: one interface unit high (taller when a list asks), zebra colors, a fold arrow
//!   slot and an indentation per level, an icon or a color, a label, and items aligned at the
//!   end that the [`ListDelegate`] draws.
//! - **Folding**: a click on the arrow folds or unfolds a row (with Shift, its whole subtree)
//!   with an animation; a folded row shows how many rows it hides, or what the delegate
//!   counts of them by kind ([`ListDelegate::summarize_folded`]).
//! - **Selection**: a click selects a row and makes it active, Ctrl (Command on Apple
//!   platforms) adds or removes one, Shift selects a range, Alt adds one and leaves the active
//!   row as it is; a click on the empty space clears the selection. A secondary press selects
//!   the row under it unless the list says otherwise. The keyboard moves the active row, folds
//!   and unfolds.
//! - **Renaming** ([`ListState::rename`]): a text field over a row's label, Enter keeping the
//!   text ([`ListResponse::renamed`]) and Escape restoring it.
//! - **Marks of state**: a dimmed row (hidden, or inside what is), and a dot before a row in
//!   lists that keep a column for one (the active object).
//! - **Drag and drop**: dragged rows go before, after or into a row; below the last child of
//!   a subtree, the pointer's indentation picks the level. The list refuses places inside the
//!   dragged rows, the delegate decides the rest and may name another place (the collection a
//!   member lies in). A single row slides along the pointer and the rows make room where it
//!   would land; several rows travel as a pill counting them, a line previewing the drop. The
//!   row they go into is highlighted. The application moves its own data when
//!   [`ListResponse::dropped`] says so.
//! - **Picking** ([`ListOptions::picking`]): while the application asks for a row (an
//!   eyedropper), the cursor is a crosshair over the rows, only those the delegate lets be
//!   picked ([`ListDelegate::can_pick`]) light under the pointer, and a click on one reports it
//!   ([`ListResponse::picked`]). Nothing is selected, dragged, renamed or opened meanwhile; the
//!   rows still fold and scroll, and the items at their ends still work.

mod drag;
mod draw;
mod interact;
mod layout;
mod state;
mod style;
mod summary;

#[cfg(test)]
mod tests;

use core::time::Duration;

use koebi_core::input::{Key, ModifierKey, Modifiers};
use koebi_core::{Color, Extent, Rect, Vec2};
use koebi_input::{ActionDef, ActionGroup, ActionKind, Context, Hint, ModifierRule, Shortcut};

use crate::id::WidgetId;
use crate::ui::Ui;
use crate::widgets::repeating;
use crate::widgets::scroll::ScrollAxes;
pub use drag::Landing;
use koebi_icons::IconId;
pub use state::ListState;
pub use style::{FoundColors, ListStyle};
pub use summary::{RowSummary, SummaryPart};

/// A list: its keys apply where the pointer is over it.
pub const LIST: Context = Context::new("list");

/// Selects the row below the active one.
pub static LIST_NEXT: ActionDef = ActionDef {
    id: "list.next",
    label: "Next row",
    description: "Selects the row below the active one and makes it active.",
    context: LIST,
    defaults: &[repeating(Key::Down)],
    repeats: true,
    when: None,
    hint: Some(Hint::new(ActionKind::Navigate, 6)),
};

/// Selects the row above the active one.
pub static LIST_PREVIOUS: ActionDef = ActionDef {
    id: "list.previous",
    label: "Previous row",
    description: "Selects the row above the active one and makes it active.",
    context: LIST,
    defaults: &[repeating(Key::Up)],
    repeats: true,
    when: None,
    hint: Some(Hint::new(ActionKind::Navigate, 5)),
};

/// Extends the selection to the row below the active one.
pub static LIST_EXTEND_NEXT: ActionDef = ActionDef {
    id: "list.extend-next",
    label: "Extend selection down",
    description: "Selects the rows from the first one selected to the row below the active one.",
    context: LIST,
    defaults: &[repeating(Key::Down).with(ModifierKey::Shift)],
    repeats: true,
    when: None,
    hint: Some(Hint::new(ActionKind::Select, 3)),
};

/// Extends the selection to the row above the active one.
pub static LIST_EXTEND_PREVIOUS: ActionDef = ActionDef {
    id: "list.extend-previous",
    label: "Extend selection up",
    description: "Selects the rows from the first one selected to the row above the active one.",
    context: LIST,
    defaults: &[repeating(Key::Up).with(ModifierKey::Shift)],
    repeats: true,
    when: None,
    hint: Some(Hint::new(ActionKind::Select, 2)),
};

/// Unfolds the active row, or goes to its first child.
pub static LIST_UNFOLD: ActionDef = ActionDef {
    id: "list.unfold",
    label: "Unfold",
    description: "Unfolds the active row, or goes to its first child when it is unfolded.",
    context: LIST,
    defaults: &[Shortcut::key(Key::Right)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Fold, 5)),
};

/// Folds the active row, or goes to its parent.
pub static LIST_FOLD: ActionDef = ActionDef {
    id: "list.fold",
    label: "Fold",
    description: "Folds the active row, or goes to its parent when it is folded or has no \
                  children.",
    context: LIST,
    defaults: &[Shortcut::key(Key::Left)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Fold, 5)),
};

/// Selects every row; while a search found rows, those alone.
pub static LIST_SELECT_ALL: ActionDef = ActionDef {
    id: "list.select-all",
    label: "Select all",
    description: "Selects every row of the list, folded ones included; while a search found rows, those alone.",
    context: LIST,
    defaults: &[Shortcut::key(Key::A).primary()],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Select, 6)),
};

/// The actions of lists, for the keymap.
pub static LIST_ACTIONS: ActionGroup = ActionGroup {
    name: "Lists",
    actions: &[
        &LIST_NEXT,
        &LIST_PREVIOUS,
        &LIST_EXTEND_NEXT,
        &LIST_EXTEND_PREVIOUS,
        &LIST_UNFOLD,
        &LIST_FOLD,
        &LIST_SELECT_ALL,
    ],
};

/// How fast rows scroll while dragged rows press against the top or bottom edge, in rows per
/// second at the edge.
const AUTO_SCROLL_ROWS_PER_SECOND: f32 = 12.0;

/// Child ids of a list's parts, away from its scroll area's own (`id.with(1)`, `id.with(2)`).
const ROWS: u64 = 10;
const FOLDS: u64 = 11;
const BACKGROUND: u64 = 12;
const RENAME: u64 = 13;

/// What a row shows before its label.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum ItemMark {
    /// Nothing: the label starts after the fold arrow's slot.
    #[default]
    None,
    /// A line icon.
    Icon(IconId),
    /// A color: a layer's, a color in use.
    Color(Color),
    /// A line icon in a color of its own: a layer of a color tag.
    Tinted(IconId, Color),
    /// A preview of what the row stands for, as tall as the row leaves room for, over a
    /// checkerboard: the image the list's delegate gives ([`ListDelegate::preview`]), this
    /// icon while it gives none. Meant for rows taller than one unit
    /// ([`ListOptions::row_height`]).
    Preview(IconId),
}

/// The image a row's preview shows ([`ItemMark::Preview`]): a part of an image of the
/// renderer, a cell of an atlas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemPreview {
    /// The image.
    pub image: koebi_render::ImageId,
    /// Its part shown, in its normalized coordinates ([`koebi_render::ImagePrimitive::uv`]).
    pub uv: Rect,
}

/// How the line along the children of a row looks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum TreeGuide {
    /// A plain line, in the color of `outliner.tree-line.color`.
    #[default]
    Line,
    /// A plain line in this color: the color tag of a collection.
    Color(Color),
    /// A dotted line, in the color of `outliner.tree-line.color.dotted`: a looser relation, such
    /// as a parent object.
    Dotted,
}

/// A row of a list, as the application gives it.
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent looks of a row, each set by the application"
)]
pub struct ListItem<'a> {
    /// The application's stable key for the row: folding, selection and drops refer to it.
    pub id: u64,
    /// Nesting level, 0 at the top: a row is the parent of the deeper rows that follow it.
    pub depth: u16,
    /// Text of the row.
    pub label: &'a str,
    /// Icon or color before the label.
    pub mark: ItemMark,
    /// How the line along its children looks, in a tree that shows lines.
    pub guide: TreeGuide,
    /// Its content faded: what it shows is hidden, or lies inside what is.
    pub dimmed: bool,
    /// A line across its mark and its label, in the label's color: what it shows is switched
    /// off, as a muted paint.
    pub struck: bool,
    /// A dot before it, in a list that keeps a column for dots ([`ListOptions::dots`]).
    pub dot: bool,
    /// Found by a search: its background and label in the search's colors
    /// ([`ListStyle::found`]).
    pub found: bool,
    /// Icons after its mark, before its label, in the label's color, in order: what the row
    /// is to the row it lies under (a mask, what an object clips), how it differs from what it
    /// would be (customized).
    pub badges: [Option<IconId>; 2],
}

impl<'a> ListItem<'a> {
    /// A top-level row with a label and no mark.
    pub const fn new(id: u64, label: &'a str) -> Self {
        Self {
            id,
            depth: 0,
            label,
            mark: ItemMark::None,
            guide: TreeGuide::Line,
            dimmed: false,
            struck: false,
            dot: false,
            found: false,
            badges: [None; 2],
        }
    }

    /// The same row, showing `badges` after its mark, those given in order
    /// ([`ListItem::badges`]).
    #[must_use]
    pub const fn with_badges(mut self, badges: [Option<IconId>; 2]) -> Self {
        self.badges = badges;
        self
    }

    /// The same row, dimmed or not.
    #[must_use]
    pub const fn with_dimmed(mut self, dimmed: bool) -> Self {
        self.dimmed = dimmed;
        self
    }

    /// The same row, struck through or not ([`ListItem::struck`]).
    #[must_use]
    pub const fn with_struck(mut self, struck: bool) -> Self {
        self.struck = struck;
        self
    }

    /// The same row, with a dot before it or not.
    #[must_use]
    pub const fn with_dot(mut self, dot: bool) -> Self {
        self.dot = dot;
        self
    }

    /// The same row, found by a search or not.
    #[must_use]
    pub const fn with_found(mut self, found: bool) -> Self {
        self.found = found;
        self
    }

    /// The same row, the line along its children looking as `guide` says.
    #[must_use]
    pub const fn with_guide(mut self, guide: TreeGuide) -> Self {
        self.guide = guide;
        self
    }

    /// The same row, at nesting level `depth`.
    #[must_use]
    pub const fn with_depth(mut self, depth: u16) -> Self {
        self.depth = depth;
        self
    }

    /// The same row, showing `icon` before its label.
    #[must_use]
    pub const fn with_icon(mut self, icon: IconId) -> Self {
        self.mark = ItemMark::Icon(icon);
        self
    }

    /// The same row, showing `icon` in `color` before its label.
    #[must_use]
    pub const fn with_tinted_icon(mut self, icon: IconId, color: Color) -> Self {
        self.mark = ItemMark::Tinted(icon, color);
        self
    }

    /// The same row, showing `color` before its label.
    #[must_use]
    pub const fn with_color(mut self, color: Color) -> Self {
        self.mark = ItemMark::Color(color);
        self
    }

    /// The same row, showing a preview before its label ([`ItemMark::Preview`]), `icon` while
    /// it has none.
    #[must_use]
    pub const fn with_preview(mut self, icon: IconId) -> Self {
        self.mark = ItemMark::Preview(icon);
        self
    }
}

/// How rows are selected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ListSelection {
    /// Rows cannot be selected.
    None,
    /// One row at a time.
    Single,
    /// Any rows: Ctrl (Command) adds or removes one, Shift selects a range.
    #[default]
    Multiple,
}

/// What a list does: every behaviour is optional.
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent switches, one per behaviour of the list"
)]
pub struct ListOptions {
    /// Height of a row; `None` takes the style's, one interface unit.
    pub row_height: Option<f32>,
    /// Alternate row backgrounds.
    pub zebra: bool,
    /// Fold arrows and indentation: rows followed by deeper rows fold. Without it, every row
    /// is a top-level row.
    pub tree: bool,
    /// Lines from parents along their children.
    pub lines: bool,
    /// The number of rows a folded row hides, after its label.
    pub counts: bool,
    /// How rows are selected.
    pub selection: ListSelection,
    /// Rows can be dragged before or after others (and into them in a tree).
    pub drag: bool,
    /// A secondary press on a row selects it first, unless it is selected: the menu it opens
    /// is about that row. Without it, the selection stays as it was (the Outliner's, as
    /// Carto's).
    pub secondary_selects: bool,
    /// A column before the rows for their dots ([`ListItem::dot`]).
    pub dots: bool,
    /// Rows are picked rather than selected, while the application asks for one (an
    /// eyedropper): see the module's documentation.
    pub picking: bool,
}

impl ListOptions {
    /// A flat list: zebra rows, multiple selection, no dragging.
    pub const LIST: Self = Self {
        row_height: None,
        zebra: true,
        tree: false,
        lines: false,
        counts: false,
        selection: ListSelection::Multiple,
        drag: false,
        secondary_selects: true,
        dots: false,
        picking: false,
    };

    /// A tree: folding with lines and counts, multiple selection, drag and drop.
    pub const TREE: Self = Self {
        row_height: None,
        zebra: true,
        tree: true,
        lines: true,
        counts: true,
        selection: ListSelection::Multiple,
        drag: true,
        secondary_selects: true,
        dots: false,
        picking: false,
    };
}

impl Default for ListOptions {
    fn default() -> Self {
        Self::LIST
    }
}

/// Where dragged rows would go, relative to a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DropPlace {
    /// Just before the row, at its level.
    Before(u64),
    /// Just after the row and its children, at its level.
    After(u64),
    /// Inside the row, after its children.
    Into(u64),
    /// Onto the row's preview ([`ItemMark::Preview`]): a meaning of the delegate's own, such as
    /// an Outliner's masks. Asked first while the pointer lies over a preview in the middle half
    /// of its row, whose edges stay between rows; only its well stands out.
    OnPreview(u64),
}

impl DropPlace {
    /// The row the place lies at.
    #[must_use]
    pub const fn row(self) -> u64 {
        match self {
            Self::Before(row) | Self::After(row) | Self::Into(row) | Self::OnPreview(row) => row,
        }
    }
}

/// A secondary press on a list: open a context menu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ListContextMenu {
    /// Where the press happened.
    pub at: Vec2,
    /// The row pressed (now selected, when [`ListOptions::secondary_selects`]), or `None` for
    /// the empty space.
    pub row: Option<u64>,
}

/// What happened to a list this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ListResponse {
    /// The selection or the active row changed.
    pub selection_changed: bool,
    /// The row double-clicked: open it, rename it.
    pub double_clicked: Option<u64>,
    /// A secondary press, for a context menu.
    pub context_menu: Option<ListContextMenu>,
    /// Rows were dropped there: [`ListState::dragged`] lists them, in display order.
    pub dropped: Option<DropPlace>,
    /// The row renamed: its new name is [`ListState::rename_text`], until another rename.
    pub renamed: Option<u64>,
    /// The row a click selected or deselected: rows showing the same thing as it follow it
    /// (an object listed twice).
    pub clicked: Option<u64>,
    /// The row a click picked ([`ListOptions::picking`]).
    pub picked: Option<u64>,
}

/// What the application decides about its list. Every method has a default: `&mut ()` lets
/// every row be dragged anywhere and draws nothing at the rows' ends.
pub trait ListDelegate {
    /// Whether a press on `row` may drag it.
    fn can_drag(&self, row: u64) -> bool {
        let _ = row;
        true
    }

    /// Whether `row` may be picked ([`ListOptions::picking`]): it lights under the pointer, and
    /// a click picks it. By default every row.
    fn can_pick(&self, row: u64) -> bool {
        let _ = row;
        true
    }

    /// Where the rows `dragged` (in display order) go when the pointer points at `place`:
    /// there, at another place (the collection a member's row lies in), or `None` when they
    /// may not go there. The list already refuses places inside the dragged rows themselves.
    /// Over a row's preview, [`DropPlace::OnPreview`] is asked first: by default, the rows go
    /// there, so a delegate that gives previews refuses it unless it means something.
    /// Asked for a few places each frame of a drag: the delegate may keep what it works out
    /// from `dragged` until they change.
    fn drop_at(&mut self, dragged: &[u64], place: DropPlace) -> Option<DropPlace> {
        let _ = dragged;
        Some(place)
    }

    /// Where a single dragged row shows once dropped at `place` (a place [`Self::drop_at`]
    /// gave), while it slides there: by default, it moves there.
    fn lands(&self, dragged: u64, place: DropPlace) -> Landing {
        let _ = dragged;
        Landing::moved(place)
    }

    /// Counts what the rows `dragged` carry by kind into `summary`, for the pill that carries
    /// several (each frame of their drag): by default, the rows by their icons.
    fn summarize(&mut self, dragged: &[u64], summary: &mut RowSummary) {
        let _ = (dragged, summary);
    }

    /// Counts what the folded row `item` holds by kind into `summary`, shown after its label
    /// in place of the number of rows it hides (each frame it shows folded, and as it slides
    /// dragged alone), whatever [`ListOptions::counts`] says; the kinds past the row's room are
    /// left out. By default nothing, and the number shows.
    fn summarize_folded(&mut self, item: &ListItem<'_>, summary: &mut RowSummary) {
        let _ = (item, summary);
    }

    /// Draws the items at the end of `item`'s row (visibility toggles, values), right-aligned
    /// in `rect`, and returns the width they took: the label ends before them.
    fn row_end(&mut self, ui: &mut Ui<'_>, item: &ListItem<'_>, rect: Rect) -> f32 {
        let _ = (ui, item, rect);
        0.0
    }

    /// The image of `item`'s preview ([`ItemMark::Preview`]), `extent` physical pixels in its
    /// row: asked each frame for the rows in sight only, and for a dragged row sliding. `None`
    /// shows the row's icon. By default none.
    fn preview(&mut self, item: &ListItem<'_>, extent: Extent) -> Option<ItemPreview> {
        let _ = (item, extent);
        None
    }
}

impl ListDelegate for () {}

/// Where the parts of a list's rows go this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Metrics {
    row_height: f32,
    /// Indentation per level: none in a flat list.
    indent: f32,
    /// Where the rows' content starts, horizontally.
    start: f32,
    /// The side of a row's preview ([`ItemMark::Preview`]).
    preview: f32,
}

/// `true` when the platform's primary modifier is held: Ctrl, or Command on Apple platforms.
fn primary_held(modifiers: Modifiers) -> bool {
    match ModifierRule::PRIMARY {
        ModifierKey::Gui => modifiers.gui(),
        _ => modifiers.ctrl(),
    }
}

impl Ui<'_> {
    /// A list or a tree of `items` over `rect`: the rows in display order, depth first (see
    /// [`ListItem::depth`]). `options` turns its behaviours on, `delegate` decides where
    /// dragged rows may go and draws the items at the rows' ends. Rows scroll with the wheel
    /// and an overlay scrollbar; the keyboard acts on the list under the pointer
    /// ([`LIST_ACTIONS`]).
    pub fn list(
        &mut self,
        id: WidgetId,
        rect: Rect,
        state: &mut ListState,
        items: &[ListItem<'_>],
        options: &ListOptions,
        delegate: &mut impl ListDelegate,
    ) -> ListResponse {
        let styles = self.styles();
        let style = styles.list;
        let mut response = ListResponse::default();
        let row_height = options.row_height.unwrap_or(style.row_height).max(1.0);
        if state.lay_out(items, options.tree, row_height, self.input().time(), &style) {
            // A fold is opening or closing: the next frame continues it.
            self.request_redraw_after(Duration::from_millis(16));
        }
        state.center_asked(row_height, rect.height());
        let viewport = rect;
        let metrics = Metrics {
            row_height,
            indent: if options.tree { style.indent } else { 0.0 },
            start: viewport.min.x + style.padding + if options.dots { style.dot_slot } else { 0.0 },
            preview: (row_height - 2.0 * style.preview_inset).max(styles.icon.size),
        };
        if state.drag.is_none() && !options.picking && self.pointer_within(id) {
            response.selection_changed |=
                self.list_keys(state, items, options, viewport.height(), row_height);
        }
        self.list_drag(
            state,
            items,
            options,
            delegate,
            viewport,
            metrics,
            &mut response,
        );

        state.rename_drawn = false;
        let mut scroll = state.scroll;
        let content = Vec2::new(0.0, state.height);
        self.zone(rect, LIST, |ui| {
            ui.scroll_area(
                id,
                rect,
                &mut scroll,
                content,
                ScrollAxes::Vertical,
                |ui, view| {
                    ui.list_rows(
                        id,
                        view.origin,
                        view.viewport,
                        state,
                        items,
                        options,
                        delegate,
                        metrics,
                        &mut response,
                    );
                },
            );
        });
        state.scroll = scroll;
        // A rename whose row did not show (scrolled away, folded) keeps its text, as a field
        // no longer shown does.
        if let Some((row, _)) = state.renaming
            && !state.rename_drawn
        {
            state.renaming = None;
            state.renamed = Some(row);
        }
        response.renamed = state.renamed.take();
        self.list_pill(state, items, delegate, metrics);
        if self.input().released() {
            state.drag = None;
            state.end_slide();
        }
        // Rows drawn before a change of the selection show it on the next frame, and folds
        // changed this frame start animating then.
        if response.selection_changed || !state.folds.is_empty() {
            self.request_redraw_after(Duration::ZERO);
        }
        response
    }
}

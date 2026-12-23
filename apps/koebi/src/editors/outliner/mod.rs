//! The Outliner: the document as a tree of rows, in its Collections mode ([`rows`]), edited in
//! place ([ADR 0032]).
//!
//! - **Rows** come from the document, built again only when it changes: the project, its
//!   collections and their members, the objects in none, the pages; under each object what it
//!   holds (its linked data, its paints and their marks) and the objects under it. An object
//!   holding rows starts folded, as Blender's do. Hidden rows are dimmed, and what lies inside
//!   them; the active object's rows carry a dot.
//! - **The top bar** ([`bar`]) holds a search, a filter ([`filter`]) and the sync with a
//!   viewport ([`sync`]): what they leave out gives its place to what lies under it; what the
//!   search finds shows on the search's colors, with what it lies under. While a search is typed
//!   the rows have a list of their own, nothing folded at first: the folds and the scroll
//!   position of the whole list come back with it cleared. The rows built without collections
//!   have a list of their own as well.
//! - **The selection is the session's**, shared with every editor: a click selects, Ctrl
//!   toggles, Shift selects a range from the active row, Alt adds a row and leaves the active
//!   one; a click below the rows deselects; a right click leaves the selection as it is. An
//!   object's rows are selected together; the rows of what it holds select it, a mark's the
//!   mark too. What another editor selects shows here at once.
//! - **Each row's end** holds its toggles ([`ends`]): the eye of an object or a collection, and
//!   whether a collection's members can be selected. Each click is one undo step.
//! - **Renaming** in place: a double click on an object, a collection or a page; Enter keeps
//!   the name, Escape the old one. A name is one undo step.
//! - **Dragging** in Collections mode ([`drag`]): objects move into a collection or out to the
//!   project, linked instead with the primary modifier; collections move into collections. A
//!   single row slides and the rows open where it lands; several travel as a pill counting
//!   them. Each drop is one undo step.
//! - **Context menus** ([`menu`]): the right button over a collection, an object, a page, the
//!   project or the empty space opens their menu; it selects nothing.
//! - **Keys** where the pointer is over an Outliner: Delete ([`crate::operations::outliner`]),
//!   Numpad . shows the active object's row in the middle, fold and unfold all, and the list's
//!   own (arrows, Ctrl+A).
//!
//! Each Outliner keeps its own folds, scroll position, search, filter and sync ([`View`]).
//!
//! [ADR 0032]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0032-editing-across-editors.md

pub(crate) mod bar;
mod drag;
mod edit;
mod ends;
pub(crate) mod filter;
mod menu;
pub(crate) mod rows;
mod summary;
pub(crate) mod sync;
#[cfg(test)]
mod tests;

use koebi_core::input::Key;
use koebi_core::{Color, Rect};
use koebi_design::{DesignSystem, Resolve};
use koebi_doc::session::{MarkRef, Owner};
use koebi_doc::{ColorTag, Document, NodeId, Session, ops};
use koebi_i18n::{n_, tr};
use koebi_input::{ActionDef, ActionGroup, ActionKind, Condition, Context, Hint, Shortcut};
use koebi_tokens::component;
use koebi_ui::{ListItem, ListOptions, ListState, TreeGuide, Ui, WidgetId};
use koebi_workspace::EditorId;

use ends::{ENDS, Ends};
use filter::{Filter, Listing, State};
use rows::{Guide, Kind, Rows, Target};

use super::mark_shapes::shape_choice;
use super::viewport::Chosen;

/// The outliner: its keys apply where the pointer is over one.
pub(crate) const OUTLINER: Context = Context::new("outliner");

/// What folding every row and unfolding them depend on: whether one is unfolded.
const FOLDS: &str = "outliner.folds";

/// Unfolds every row, when all are folded.
pub(crate) static UNFOLD_ALL: ActionDef = ActionDef {
    id: "outliner.unfold-all",
    label: n_!("Unfold all"),
    description: n_!("Unfolds every row of the outliner that holds others, when all are folded."),
    context: OUTLINER,
    defaults: &[Shortcut::key(Key::KeypadPlus)],
    repeats: false,
    when: Some(Condition::new(FOLDS, n_!("when every row is folded"))),
    hint: Some(Hint::new(ActionKind::Fold, 4)),
};

/// Folds every row, when one is unfolded.
pub(crate) static FOLD_ALL: ActionDef = ActionDef {
    id: "outliner.fold-all",
    label: n_!("Fold all"),
    description: n_!(
        "Folds every row of the outliner that holds others, the project's aside, when one is unfolded."
    ),
    context: OUTLINER,
    defaults: &[Shortcut::key(Key::KeypadMinus)],
    repeats: false,
    when: Some(Condition::new(FOLDS, n_!("when a row is unfolded"))),
    hint: Some(Hint::new(ActionKind::Fold, 4)),
};

/// Shows the active object's row in the middle of the outliner.
pub(crate) static SHOW_ACTIVE: ActionDef = ActionDef {
    id: "outliner.show-active",
    label: n_!("Show Active"),
    description: n_!(
        "Unfolds what holds the active object's row and scrolls it to the middle of the outliner."
    ),
    context: OUTLINER,
    defaults: &[Shortcut::key(Key::KeypadPeriod)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Navigate, 5)),
};

/// The outliner's actions, for the keymap.
pub(crate) static ACTIONS: ActionGroup = ActionGroup {
    name: n_!("Outliner"),
    actions: &[
        &crate::operations::outliner::DELETE,
        &SHOW_ACTIVE,
        &UNFOLD_ALL,
        &FOLD_ALL,
        &sync::SYNC_CANCEL,
    ],
};

/// The owner of the selections an Outliner makes: they wait while another editor's gesture
/// is in progress.
pub(crate) fn owner(editor: EditorId) -> Owner {
    Owner((3 << 32) | u64::from(editor.get()))
}

/// What one Outliner keeps: its rows, the lists' states (folds, selection and scroll), its
/// search, its filter and its sync.
#[derive(Clone, Debug, Default)]
pub(crate) struct View {
    /// The list without a search: folds, the selection of its rows, the active row, the scroll
    /// position.
    pub(crate) list: ListState,
    /// The same, for the rows built without collections.
    flat: ListState,
    /// The rows of objects holding others each of those lists has met: they start folded.
    met: [edit::Met; 2],
    /// The list while a search is typed, nothing folded at first.
    found: ListState,
    rows: Rows,
    /// The rows listed, as the filter and the search keep them.
    listing: Listing,
    /// What the rows listed keep.
    pub(crate) filter: Filter,
    /// The search typed in the top bar.
    pub(crate) search: String,
    /// The viewport it is synced with: it lists only the pages that one shows ([`sync`]).
    sync: Option<EditorId>,
    /// Whether it waits for the viewport to sync with.
    waiting: bool,
    /// The top bar's own state.
    bar: bar::Bar,
    /// The document generation and outline revision the rows were built from, with or without
    /// collections.
    built: Option<(u64, u64, bool)>,
    /// The document revision the rows' hidden and dimmed marks were worked out at.
    styled: Option<u64>,
    /// What the rows were listed with: the document generation and outline revision, the
    /// revision of the objects' state the filter keeps ([`changes`]), and the filter.
    listed: Option<(u64, u64, u64, Filter)>,
    /// The search the rows were listed with.
    searched: String,
    /// The pages the rows were listed with, sorted, when they were listed for a viewport.
    scope: Vec<NodeId>,
    /// Whether the rows were listed for a viewport, with [`View::scope`]'s pages alone.
    scoped: bool,
    /// The document generation and focus revision the list's selection follows.
    synced: Option<(u64, u64)>,
    /// Scratch space for the count of what dragged rows carry ([`drag::summarize`]).
    carried: drag::Carried,
    /// What each row listed holds, for the folded ones: worked out with the selection.
    summaries: summary::Summaries,
    /// Its context menu.
    menu: menu::ContextMenu,
}

impl View {
    /// Whether the rows listed come from a search: [`View::found`] is the list then.
    fn searching(&self) -> bool {
        !self.searched.trim().is_empty()
    }

    /// The list in use.
    fn current(&self) -> &ListState {
        if self.searching() {
            &self.found
        } else if self.filter.collections() {
            &self.list
        } else {
            &self.flat
        }
    }

    /// The list in use, the rows and those listed.
    fn parts(&mut self) -> (&mut ListState, &Rows, &Listing) {
        let list = if self.searching() {
            &mut self.found
        } else if self.filter.collections() {
            &mut self.list
        } else {
            &mut self.flat
        };
        (list, &self.rows, &self.listing)
    }

    /// What the workspace saves of this Outliner: its filter, its search and its sync.
    pub(crate) fn saved(&self) -> (Filter, &str, Option<EditorId>) {
        (self.filter, &self.search, self.sync)
    }

    /// Takes back what the workspace saved of this Outliner.
    pub(crate) fn restore(&mut self, filter: Filter, search: &str, sync: Option<EditorId>) {
        self.filter = filter;
        search.clone_into(&mut self.search);
        self.sync_with(sync);
    }
}

/// What the objects' state `state` keeps depends on: the revision of the selection for the
/// selected and the active ones, the document's for the visible and selectable ones (eyes,
/// collections); nothing besides the outline for every object.
fn changes(state: State, document: &Document) -> u64 {
    match state {
        State::All => 0,
        State::Selected | State::Active => document.focus_revision(),
        State::Visible | State::Selectable => document.revision(),
    }
}

/// What an Outliner shows and edits for one frame.
pub(crate) struct Shown<'a> {
    /// The editor showing the Outliner: whose selections it makes ([`owner`]).
    pub(crate) editor: EditorId,
    /// The document's generation: another document shows anew.
    pub(crate) generation: u64,
    /// The session of the document shown, edited by the Outliner.
    pub(crate) session: &'a mut Session,
    /// The design system, for the Outliner's own colors.
    pub(crate) design: &'a DesignSystem,
    /// The pages the viewport it is synced with shows, sorted: it lists only them and the
    /// objects on them. `None` lists everything.
    pub(crate) pages: Option<&'a [NodeId]>,
    /// The window: its menus stay inside.
    pub(crate) window: Rect,
}

/// The colors of the Outliner's own parts, from its tokens.
#[derive(Clone, Copy, Debug)]
struct Style {
    toggle: Color,
    toggle_hover: Color,
    toggle_off: Color,
    tags: [Color; 8],
}

impl Style {
    fn resolve(tokens: &impl Resolve) -> Self {
        Self {
            toggle: tokens.get(component::OUTLINER_TOGGLE_COLOR_DEFAULT),
            toggle_hover: tokens.get(component::OUTLINER_TOGGLE_COLOR_HOVER),
            toggle_off: tokens.get(component::OUTLINER_TOGGLE_COLOR_OFF),
            tags: [
                tokens.get(component::OUTLINER_COLLECTION_RED),
                tokens.get(component::OUTLINER_COLLECTION_ORANGE),
                tokens.get(component::OUTLINER_COLLECTION_YELLOW),
                tokens.get(component::OUTLINER_COLLECTION_GREEN),
                tokens.get(component::OUTLINER_COLLECTION_BLUE),
                tokens.get(component::OUTLINER_COLLECTION_VIOLET),
                tokens.get(component::OUTLINER_COLLECTION_PINK),
                tokens.get(component::OUTLINER_COLLECTION_BROWN),
            ],
        }
    }

    /// The color of `tag`; `None` for no tag.
    fn tag(&self, tag: ColorTag) -> Option<Color> {
        let index = match tag {
            ColorTag::None => return None,
            ColorTag::Red => 0,
            ColorTag::Orange => 1,
            ColorTag::Yellow => 2,
            ColorTag::Green => 3,
            ColorTag::Blue => 4,
            ColorTag::Violet => 5,
            ColorTag::Pink => 6,
            ColorTag::Brown => 7,
        };
        self.tags.get(index).copied()
    }
}

/// The list's behaviours: a tree whose right clicks leave the selection, with a column for the
/// active object's dot; its rows drag as [`drag`] says.
const OPTIONS: ListOptions = ListOptions {
    drag: true,
    secondary_selects: false,
    dots: true,
    ..ListOptions::TREE
};

/// The icon of a row of `kind`, and its color when it has one of its own. A mark's row shows
/// its shape instead ([`mark_look`]): marks of every shape show as marks in a summary.
fn icon_of(kind: Kind, style: &Style) -> (koebi_icons::IconId, Option<Color>) {
    match kind {
        Kind::Project => (koebi_icons::objects::DOCUMENT, None),
        Kind::Collection(tag) => (koebi_icons::objects::FOLDER, style.tag(tag)),
        Kind::Group => (koebi_icons::objects::SHAPE_CATEGORY, None),
        Kind::Instance => (koebi_icons::actions::NEW_INSTANCE, None),
        Kind::Rectangle => (koebi_icons::shapes::RECTANGLE, None),
        Kind::Ellipse => (koebi_icons::shapes::ELLIPSE, None),
        Kind::Polygon => (koebi_icons::shapes::TRIANGLE, None),
        Kind::Path => (koebi_icons::curves::BEZIER, None),
        Kind::Page => (koebi_icons::objects::FRAME_FILLED, None),
        Kind::Fill => (koebi_icons::tools::COLORIZE, None),
        Kind::PatternFill => (koebi_icons::view::TEXTURE, None),
        Kind::InstancedFill => (koebi_icons::view::BACKGROUND_DOT_SMALL, None),
        Kind::Stroke => (koebi_icons::tools::DRAW, None),
        Kind::Mark => (koebi_icons::modes::LINE_MARK, None),
        Kind::Linked => (koebi_icons::actions::THREE_BALLS, None),
    }
}

/// The name of a paint's row of `kind`, in the language shown.
fn paint_name(kind: Kind) -> &'static str {
    match kind {
        Kind::PatternFill => tr("Pattern Fill"),
        Kind::InstancedFill => tr("Instanced Fill"),
        Kind::Stroke => tr("Stroke"),
        _ => tr("Fill"),
    }
}

/// The name and icon of `mark`'s row: its first object's shape, in the language shown; an
/// empty mark's.
fn mark_look(document: &Document, mark: MarkRef) -> (&'static str, koebi_icons::IconId) {
    let first = ops::stroke_settings(document, mark.stroke)
        .and_then(|settings| settings.marks.get(usize::try_from(mark.index).ok()?))
        .and_then(|mark| mark.objects.first());
    match first {
        Some(object) => {
            let (_, name, icon) = shape_choice(object.shape);
            (tr(name), icon)
        }
        None => (tr("Empty Mark"), koebi_icons::marks::EMPTY),
    }
}

/// Fills `items` with the rows of `rows` that `listing` lists, from `document`: the active
/// object's carry a dot, those a search found show it. Paints and marks are named by their
/// kinds and shapes, which their settings may change without the rows being built again.
fn items<'a>(
    rows: &'a Rows,
    listing: &Listing,
    document: &Document,
    style: &Style,
    items: &mut Vec<ListItem<'a>>,
) {
    items.clear();
    let active = document.selection().active();
    items.extend(listing.listed().iter().filter_map(|listed| {
        let row = rows.at(listed.row)?;
        let guide = match row.guide {
            Guide::Line => TreeGuide::Line,
            Guide::Dotted => TreeGuide::Dotted,
            Guide::Tag(tag) => style.tag(tag).map_or(TreeGuide::Line, TreeGuide::Color),
        };
        // The project's row names it in the language shown.
        let (name, mark) = match row.target {
            Target::Project => (tr("Project"), None),
            Target::Paint { .. } => (paint_name(row.kind), None),
            Target::Mark { mark, .. } => {
                let (name, icon) = mark_look(document, mark);
                (name, Some(icon))
            }
            _ => (rows.name(row), None),
        };
        let item = ListItem::new(row.key, name)
            .with_depth(listed.depth)
            .with_guide(guide)
            .with_dimmed(row.dimmed)
            .with_found(listed.found)
            .with_dot(matches!(row.target, Target::Object(object) if Some(object) == active));
        if let Some(icon) = mark {
            return Some(item.with_icon(icon));
        }
        Some(match icon_of(row.kind, style) {
            (icon, Some(color)) => item.with_tinted_icon(icon, color),
            (icon, None) => item.with_icon(icon),
        })
    }));
}

/// Draws an Outliner of `view` in `rect`, showing `shown`'s document, and applies its edits.
/// `items` is reused from frame to frame. Returns what its menus chose for the window to carry
/// out: an operation, a preview zone.
pub(crate) fn show(
    ui: &mut Ui<'_>,
    id: WidgetId,
    rect: Rect,
    view: &mut View,
    shown: Shown<'_>,
    items: &mut Vec<ListItem<'static>>,
) -> Option<Chosen> {
    let Shown {
        editor,
        generation,
        session,
        design,
        pages,
        window,
    } = shown;
    let style = Style::resolve(design);
    refresh(view, session.document(), generation, pages);
    if let Some(added) = view.menu.added.take() {
        edit::rename_added(view, added);
    }
    let pointer_over = ui.pointer().is_some_and(|point| rect.contains(point));
    let link = drag::links(ui.input().modifiers());
    let mut rows = super::recycle(core::mem::take(items));
    let (response, clicked) = {
        let document = session.document();
        self::items(&view.rows, &view.listing, document, &style, &mut rows);
        let searching = view.searching();
        let mut ends = Ends {
            rows: &view.rows,
            document,
            style,
            id: id.with(ENDS),
            clicked: None,
            drags: view.filter.collections(),
            link,
            carried: &mut view.carried,
            summaries: &view.summaries,
        };
        let list = if searching {
            &mut view.found
        } else if view.filter.collections() {
            &mut view.list
        } else {
            &mut view.flat
        };
        let response = ui.zone(rect, OUTLINER, |ui| {
            ui.list(id, rect, list, &rows, &OPTIONS, &mut ends)
        });
        (response, ends.clicked)
    };
    *items = super::recycle(rows);

    if let Some(key) = response.renamed {
        edit::rename(view, session, key);
    }
    if let Some(key) = response.double_clicked {
        edit::start_renaming(view, key);
    }
    if response.selection_changed {
        edit::select(view, session, editor, response.clicked);
    }
    if let Some((target, toggle)) = clicked {
        ends::switch(session, target, toggle);
    }
    if let Some(place) = response.dropped {
        drag::apply(session, &view.rows, view.current().dragged(), place, link);
    }
    if let Some(press) = response.context_menu {
        view.menu.open(press, &view.rows);
    }
    let chosen = menu::show(ui, id, view, session, editor, &style, window);
    if !pointer_over || view.current().renaming().is_some() {
        return chosen;
    }
    if ui.triggered(&SHOW_ACTIVE) {
        edit::show_active(view, session.document());
    }
    edit::fold_all(view, ui.triggered(&FOLD_ALL), ui.triggered(&UNFOLD_ALL));
    chosen
}

/// Builds the rows again when the document's outline or the filter's collections changed,
/// works out their marks again when anything else did, lists them again when what the filter,
/// the search or `pages` keep changed, and follows the session's selection when it changed:
/// what the rows listed hold, by kind, is counted again then.
fn refresh(view: &mut View, document: &Document, generation: u64, pages: Option<&[NodeId]>) {
    // Another document: what this one folded or scrolled means nothing there (its ids start
    // again, and so would its rows' keys).
    if view.built.is_some_and(|(shown, ..)| shown != generation) {
        view.list = ListState::new();
        view.flat = ListState::new();
        view.found = ListState::new();
        view.met = Default::default();
        view.menu.close();
    }
    let collections = view.filter.collections();
    let built = (generation, document.outline_revision(), collections);
    if view.built != Some(built) {
        view.rows.build(document, collections);
        view.built = Some(built);
        view.styled = Some(document.revision());
        view.listed = None;
        // Rows gone for good leave the folds and the selection of the lists of these rows; the
        // selection follows again. The other mode's list keeps its own until it shows again.
        let rows = &view.rows;
        let [met, flat_met] = &mut view.met;
        let (list, met) = if collections {
            (&mut view.list, met)
        } else {
            (&mut view.flat, flat_met)
        };
        list.retain(|key| rows.of(key).is_some());
        met.fold_new(list, rows);
        view.found.retain(|key| rows.of(key).is_some());
        view.synced = None;
    } else if view.styled != Some(document.revision()) {
        view.rows.restyle(document);
        view.styled = Some(document.revision());
    }
    let listed = (
        generation,
        document.outline_revision(),
        changes(view.filter.state, document),
        view.filter,
    );
    let scope_changed =
        view.scoped != pages.is_some() || pages.is_some_and(|pages| view.scope.as_slice() != pages);
    if view.listed != Some(listed) || view.searched != view.search || scope_changed {
        let was = view.searching();
        view.searched.clone_from(&view.search);
        if view.searching() && !was {
            view.found = ListState::new();
        }
        view.scope.clear();
        view.scope.extend_from_slice(pages.unwrap_or_default());
        view.scoped = pages.is_some();
        let kept = (view.filter, view.searched.as_str());
        let pages = view.scoped.then_some(view.scope.as_slice());
        view.listing.list(&view.rows, document, kept, pages);
        view.listed = Some(listed);
        // The active row may no longer be listed, or the other list shows: the selection
        // follows again.
        view.synced = None;
    }
    let synced = (generation, document.focus_revision());
    if view.synced != Some(synced) {
        let (list, rows, listing) = view.parts();
        edit::follow(list, rows, listing, document.selection());
        view.summaries
            .count(&view.rows, &view.listing, document.selection());
        view.synced = Some(synced);
    }
}

//! The Outliner: the document as a tree of rows, in its Collections mode ([`rows`]), edited in
//! place ([ADR 0032]).
//!
//! - **Rows** come from the document, built again only when it changes: the project, its
//!   collections and their members, the objects in none, the pages. Hidden rows are dimmed,
//!   and what lies inside them; the active object's rows carry a dot.
//! - **The top bar** ([`bar`]) holds a search and a filter ([`filter`]): what they leave out
//!   gives its place to what lies under it; what the search finds shows in green with what
//!   it lies under. While a search is typed the rows have a list of their own, nothing folded
//!   at first: the folds and the scroll position of the whole list come back with it cleared.
//! - **The selection is the session's**, shared with every editor: a click selects, Ctrl
//!   toggles, Shift selects a range from the active row, Alt adds a row and leaves the active
//!   one; a click below the rows deselects; a right click leaves the selection as it is. An
//!   object's rows are selected together. What another editor selects shows here at once.
//! - **Each row's end** holds its toggles ([`ends`]): the eye of an object or a collection, and
//!   whether a collection's members can be selected. Each click is one undo step.
//! - **Renaming** in place: a double click on an object, a collection or a page; Enter keeps
//!   the name, Escape the old one. A name is one undo step.
//! - **Keys** where the pointer is over an Outliner: Delete ([`crate::operations::outliner`]),
//!   Numpad . shows the active object's row in the middle, fold and unfold all, and the list's
//!   own (arrows, Ctrl+A).
//!
//! Each Outliner keeps its own folds, scroll position, search and filter ([`View`]).
//!
//! [ADR 0032]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0032-editing-across-editors.md

pub(crate) mod bar;
mod edit;
mod ends;
mod filter;
pub(crate) mod rows;
#[cfg(test)]
mod tests;

use koebi_core::input::Key;
use koebi_core::{Color, Rect};
use koebi_design::{DesignSystem, Resolve};
use koebi_doc::session::Owner;
use koebi_doc::{ColorTag, Document, Selection, Session};
use koebi_i18n::{n_, tr};
use koebi_input::{ActionDef, ActionGroup, ActionKind, Condition, Context, Hint, Shortcut};
use koebi_tokens::component;
use koebi_ui::{ListItem, ListOptions, ListState, TreeGuide, Ui, WidgetId};
use koebi_workspace::EditorId;

use ends::{ENDS, Ends};
use filter::{Filter, Listing};
use rows::{Guide, Kind, Rows, Target};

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
    ],
};

/// The owner of the selections an Outliner makes: they wait while another editor's gesture
/// is in progress.
pub(crate) fn owner(editor: EditorId) -> Owner {
    Owner((3 << 32) | u64::from(editor.get()))
}

/// What one Outliner keeps: its rows, the list's state (folds, selection and scroll), its
/// search and its filter.
#[derive(Clone, Debug, Default)]
pub(crate) struct View {
    /// The list without a search: folds, the selection of its rows, the active row, the scroll
    /// position.
    pub(crate) list: ListState,
    /// The list while a search is typed, nothing folded at first.
    found: ListState,
    rows: Rows,
    /// The rows listed, as the filter and the search keep them.
    listing: Listing,
    /// What the rows listed keep.
    pub(crate) filter: Filter,
    /// The search typed in the top bar.
    pub(crate) search: String,
    /// The top bar's own state.
    bar: bar::Bar,
    /// The document generation and outline revision the rows were built from, with or without
    /// collections.
    built: Option<(u64, u64, bool)>,
    /// The document revision the rows' hidden and dimmed marks were worked out at.
    styled: Option<u64>,
    /// The document generation and revision, and the filter, the rows were listed with.
    listed: Option<(u64, u64, Filter)>,
    /// The search the rows were listed with.
    searched: String,
    /// The document generation and focus revision the list's selection follows.
    synced: Option<(u64, u64)>,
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
        } else {
            &self.list
        }
    }

    /// The list in use, the rows and those listed.
    fn parts(&mut self) -> (&mut ListState, &Rows, &Listing) {
        let list = if self.searching() {
            &mut self.found
        } else {
            &mut self.list
        };
        (list, &self.rows, &self.listing)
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
/// active object's dot. Rows are not dragged yet.
const OPTIONS: ListOptions = ListOptions {
    drag: false,
    secondary_selects: false,
    dots: true,
    ..ListOptions::TREE
};

/// The icon of a row of `kind`, and its color when it has one of its own.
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
    }
}

/// Fills `items` with the rows of `rows` that `listing` lists: the active object's carry a
/// dot, those a search found show it.
fn items<'a>(
    rows: &'a Rows,
    listing: &Listing,
    selection: &Selection,
    style: &Style,
    items: &mut Vec<ListItem<'a>>,
) {
    items.clear();
    let active = selection.active();
    items.extend(listing.listed().iter().filter_map(|listed| {
        let row = rows.at(listed.row)?;
        let guide = match row.guide {
            Guide::Line => TreeGuide::Line,
            Guide::Dotted => TreeGuide::Dotted,
            Guide::Tag(tag) => style.tag(tag).map_or(TreeGuide::Line, TreeGuide::Color),
        };
        // The project's row names it in the language shown.
        let name = match row.target {
            Target::Project => tr("Project"),
            _ => rows.name(row),
        };
        let item = ListItem::new(row.key, name)
            .with_depth(listed.depth)
            .with_guide(guide)
            .with_dimmed(row.dimmed)
            .with_found(listed.found)
            .with_dot(matches!(row.target, Target::Object(object) if Some(object) == active));
        Some(match icon_of(row.kind, style) {
            (icon, Some(color)) => item.with_tinted_icon(icon, color),
            (icon, None) => item.with_icon(icon),
        })
    }));
}

/// Draws an Outliner of `view` in `rect`, showing `shown`'s document, and applies its edits.
/// `items` is reused from frame to frame.
pub(crate) fn show(
    ui: &mut Ui<'_>,
    id: WidgetId,
    rect: Rect,
    view: &mut View,
    shown: Shown<'_>,
    items: &mut Vec<ListItem<'static>>,
) {
    let Shown {
        editor,
        generation,
        session,
        design,
    } = shown;
    let style = Style::resolve(design);
    refresh(view, session.document(), generation);
    let pointer_over = ui.pointer().is_some_and(|point| rect.contains(point));
    let mut rows = super::recycle(core::mem::take(items));
    let (response, clicked) = {
        let document = session.document();
        self::items(
            &view.rows,
            &view.listing,
            document.selection(),
            &style,
            &mut rows,
        );
        let mut ends = Ends {
            rows: &view.rows,
            document,
            style,
            id: id.with(ENDS),
            clicked: None,
        };
        let list = if view.searching() {
            &mut view.found
        } else {
            &mut view.list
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
        let (list, rows, _) = view.parts();
        if let Some(row) = rows.of(key)
            && row.target != Target::Project
        {
            list.rename(key, rows.name(row));
        }
    }
    if response.selection_changed {
        edit::select(view, session, editor, response.clicked);
    }
    if let Some((target, toggle)) = clicked {
        ends::switch(session, target, toggle);
    }
    if !pointer_over || view.current().renaming().is_some() {
        return;
    }
    if ui.triggered(&SHOW_ACTIVE) {
        edit::show_active(view, session.document());
    }
    edit::fold_all(view, ui.triggered(&FOLD_ALL), ui.triggered(&UNFOLD_ALL));
}

/// Builds the rows again when the document's outline or the filter's collections changed,
/// works out their marks again when anything else did, lists them again when the document, the
/// filter or the search changed, and follows the session's selection when it changed.
fn refresh(view: &mut View, document: &Document, generation: u64) {
    // Another document: what this one folded or scrolled means nothing there (its ids start
    // again, and so would its rows' keys).
    if view.built.is_some_and(|(shown, ..)| shown != generation) {
        view.list = ListState::new();
        view.found = ListState::new();
    }
    let built = (
        generation,
        document.outline_revision(),
        view.filter.collections(),
    );
    if view.built != Some(built) {
        view.rows.build(document, view.filter.collections());
        view.built = Some(built);
        view.styled = Some(document.revision());
        // Rows gone for good leave the folds and the selection; the selection follows again.
        let rows = &view.rows;
        view.list.retain(|key| rows.of(key).is_some());
        view.found.retain(|key| rows.of(key).is_some());
        view.synced = None;
    } else if view.styled != Some(document.revision()) {
        view.rows.restyle(document);
        view.styled = Some(document.revision());
    }
    let listed = (generation, document.revision(), view.filter);
    if view.listed != Some(listed) || view.searched != view.search {
        let was = view.searching();
        view.searched.clone_from(&view.search);
        let now = view.searching();
        if now && !was {
            view.found = ListState::new();
        }
        if now != was {
            // The other list shows: its rows follow the selection.
            view.synced = None;
        }
        view.listing
            .list(&view.rows, document, view.filter, &view.searched);
        view.listed = Some(listed);
    }
    let synced = (generation, document.focus_revision());
    if view.synced != Some(synced) {
        let (list, rows, _) = view.parts();
        edit::follow(list, rows, document.selection());
        view.synced = Some(synced);
    }
}

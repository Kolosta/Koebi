//! The Outliner: the document as a tree of rows, edited in place ([ADR 0032]), in one of two
//! modes ([`mode`]): by collections or by stacks of layers.
//!
//! - **Rows** come from the document, built again only when it changes ([`rows`]). In
//!   Collections mode: the project, its collections and their members, the objects in none, the
//!   pages; objects under their parents and groups. In Layers mode: each page and the layers of
//!   its stack, top first, groups nesting theirs, as the graph's Merges hold them. Under each
//!   object what it holds (its linked data, its paints and their marks). An object holding rows
//!   starts folded. Hidden rows are dimmed, and what lies inside them; the
//!   active object's rows carry a dot. Layers rows are taller: those of objects and groups show
//!   a preview of what they draw, live, drawn by the canvas for the rows in sight
//!   ([`crate::canvas::Previews`]).
//! - **The top bar** ([`bar`]) holds the mode, a search, a filter ([`filter`]) and the sync with
//!   a viewport ([`sync`]): what they leave out gives its place to what lies under it; what the
//!   search finds shows on the search's colors, with what it lies under. While a search is typed
//!   the rows have a list of their own, nothing folded at first: the folds and the scroll
//!   position of the whole list come back with it cleared. The rows built without collections,
//!   and those of Layers mode, have lists of their own as well.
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
//!   project, linked instead with the primary modifier; collections move into collections. In
//!   Layers mode ([`stacks`]): objects move above or below a layer, into its stack, or into a
//!   group. A single row slides and the rows open where it lands; several travel as a pill
//!   counting them. Each drop is one undo step.
//! - **Context menus** ([`menu`]): the right button over a collection, an object, a page, the
//!   project or the empty space opens their menu; it selects nothing.
//! - **Keys** where the pointer is over an Outliner: Delete ([`crate::operations::outliner`]),
//!   Numpad . shows the active object's row in the middle, fold and unfold all, and the list's
//!   own (arrows, Ctrl+A).
//!
//! Each Outliner keeps its own mode, folds, scroll position, search, filter and sync ([`View`]);
//! the workspace saves them but the scroll position, the folds for the document they are of
//! ([`folds`]).
//!
//! [ADR 0032]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0032-editing-across-editors.md

pub(crate) mod bar;
mod drag;
mod edit;
mod ends;
pub(crate) mod filter;
pub(crate) mod folds;
mod look;
mod menu;
pub(crate) mod mode;
pub(crate) mod rows;
mod stacks;
mod summary;
pub(crate) mod sync;
#[cfg(test)]
mod tests;

use koebi_core::Rect;
use koebi_core::input::Key;
use koebi_design::DesignSystem;
use koebi_doc::session::Owner;
use koebi_doc::{Document, NodeId, Session};
use koebi_i18n::n_;
use koebi_input::{ActionDef, ActionGroup, ActionKind, Condition, Context, Hint, Shortcut};
use koebi_ui::{ListItem, ListOptions, ListState, Ui, WidgetId};
use koebi_workspace::EditorId;

use ends::{ENDS, Ends};
use filter::{Filter, Listing, State};
use folds::{Folds, Met};
use look::{Style, icon_of};
use mode::Mode;
use rows::{Layout, Rows};

use super::picking::Picking;
use super::viewport::Chosen;
use crate::canvas::Previews;
use crate::modules::Capabilities;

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

/// What one Outliner keeps: its mode, its rows, the lists' states (folds, selection and
/// scroll), its search, its filter and its sync.
#[derive(Clone, Debug, Default)]
pub(crate) struct View {
    /// How it shows the document.
    pub(crate) mode: Mode,
    /// The list without a search: folds, the selection of its rows, the active row, the scroll
    /// position.
    pub(crate) list: ListState,
    /// The same, for the rows built without collections.
    flat: ListState,
    /// The same, in Layers mode.
    layers: ListState,
    /// The rows of objects holding others each of those lists has met, by [`Layout::index`]:
    /// they start folded.
    met: [Met; 3],
    /// When the document shown was made, `0` for one never saved: what saved folds are of.
    created: u64,
    /// The folds the workspace saved of each list, by [`Layout::index`], waiting for the
    /// document they are of.
    restored: [Option<Folds>; 3],
    /// Advanced whenever the workspace gives folds back.
    restorations: u64,
    /// Advanced whenever another document generation makes the lists anew: their revisions
    /// start again then.
    resets: u64,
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
    /// The document generation and outline revision the rows were built from, and how.
    built: Option<(u64, u64, Layout)>,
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
    /// What the rows dragged in Layers mode move ([`stacks::Moving`]).
    moving: stacks::Moving,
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

    /// How its rows are built: by its mode, and the filter's collections.
    fn layout(&self) -> Layout {
        self.mode.layout(self.filter.collections())
    }

    /// The list in use.
    fn current(&self) -> &ListState {
        if self.searching() {
            return &self.found;
        }
        match self.layout() {
            Layout::Collections => &self.list,
            Layout::Objects => &self.flat,
            Layout::Layers => &self.layers,
        }
    }

    /// The list in use, the rows and those listed.
    fn parts(&mut self) -> (&mut ListState, &Rows, &Listing) {
        let layout = self.layout();
        let list = if self.searching() {
            &mut self.found
        } else {
            match layout {
                Layout::Collections => &mut self.list,
                Layout::Objects => &mut self.flat,
                Layout::Layers => &mut self.layers,
            }
        };
        (list, &self.rows, &self.listing)
    }

    /// What the workspace saves of this Outliner: its mode, its filter, its search and its sync.
    pub(crate) fn saved(&self) -> Saved<'_> {
        Saved {
            mode: self.mode,
            filter: self.filter,
            search: &self.search,
            sync: self.sync,
        }
    }

    /// Takes back what the workspace saved of this Outliner.
    pub(crate) fn restore(&mut self, saved: Saved<'_>) {
        self.mode = saved.mode;
        self.filter = saved.filter;
        saved.search.clone_into(&mut self.search);
        self.sync_with(saved.sync);
    }
}

/// What the workspace saves of an Outliner ([`View::saved`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Saved<'a> {
    /// Its mode.
    pub(crate) mode: Mode,
    /// Its filter.
    pub(crate) filter: Filter,
    /// Its search.
    pub(crate) search: &'a str,
    /// The viewport it is synced with.
    pub(crate) sync: Option<EditorId>,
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
    /// When the document was made, `0` for one never saved: what its saved folds are of.
    pub(crate) created: u64,
    /// The session of the document shown, edited by the Outliner.
    pub(crate) session: &'a mut Session,
    /// The design system, for the Outliner's own colors.
    pub(crate) design: &'a DesignSystem,
    /// The pages the viewport it is synced with shows, sorted: it lists only them and the
    /// objects on them. `None` lists everything.
    pub(crate) pages: Option<&'a [NodeId]>,
    /// The window: its menus stay inside.
    pub(crate) window: Rect,
    /// The previews of objects the window's rows ask for.
    pub(crate) previews: &'a mut Previews,
    /// The eyedropper's session: while it lasts, a click on an object's row picks it.
    pub(crate) picking: &'a mut Picking,
    /// What the document's module offers: without its pages, a page's row opens no menu and
    /// keeps its name.
    pub(crate) capabilities: Capabilities,
}

/// The list's behaviours: a tree whose right clicks leave the selection, with a column for the
/// active object's dot; its rows drag as [`drag`] says.
const OPTIONS: ListOptions = ListOptions {
    drag: true,
    secondary_selects: false,
    dots: true,
    ..ListOptions::TREE
};

/// The height of the rows of `layout` at `scale` physical pixels per logical pixel, `None`
/// for the list's own: Layers rows are taller, room for previews, on whole pixels.
fn row_height(layout: Layout, style: &Style, scale: f32) -> Option<f32> {
    (layout == Layout::Layers).then(|| koebi_ui::whole_pixels(style.layers_row_height, scale))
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
        created,
        session,
        design,
        pages,
        window,
        previews,
        picking,
        capabilities,
    } = shown;
    let style = Style::resolve(design);
    refresh(
        view,
        session.document(),
        Built {
            generation,
            created,
        },
        pages,
    );
    if let Some(added) = view.menu.added.take() {
        edit::rename_added(view, added);
    }
    let pointer_over = ui.pointer().is_some_and(|point| rect.contains(point));
    let modifiers = ui.input().modifiers();
    let (link, inside) = (drag::links(modifiers), stacks::clips_inside(modifiers));
    let layout = view.layout();
    let mut rows = super::recycle(core::mem::take(items));
    let (response, clicked) = {
        let document = session.document();
        let previewed = layout == Layout::Layers;
        look::items(
            &view.rows,
            &view.listing,
            document,
            &style,
            previewed,
            &mut rows,
        );
        let searching = view.searching();
        let mut ends = Ends {
            rows: &view.rows,
            document,
            style,
            id: id.with(ENDS),
            clicked: None,
            layout,
            link,
            inside,
            carried: &mut view.carried,
            moving: &mut view.moving,
            summaries: &view.summaries,
            previews,
            picking: &*picking,
        };
        let list = if searching {
            &mut view.found
        } else {
            match layout {
                Layout::Collections => &mut view.list,
                Layout::Objects => &mut view.flat,
                Layout::Layers => &mut view.layers,
            }
        };
        let options = ListOptions {
            row_height: row_height(layout, &style, ui.scale_factor()),
            // The eyedropper's session picks the objects the rows show or belong to.
            picking: picking.is_picking(),
            ..OPTIONS
        };
        let response = ui.zone(rect, OUTLINER, |ui| {
            ui.list(id, rect, list, &rows, &options, &mut ends)
        });
        let clicked = ends.clicked;
        if let Some(object) = (response.picked)
            .and_then(|key| view.rows.of(key))
            .and_then(|row| row.target.object())
        {
            picking.pick(object);
        }
        (response, clicked)
    };
    *items = super::recycle(rows);

    if let Some(key) = response.renamed {
        edit::rename(view, session, key);
    }
    if let Some(key) = response.double_clicked {
        edit::start_renaming(view, key, capabilities);
    }
    if response.selection_changed {
        edit::select(view, session, editor, response.clicked);
    }
    if let Some((target, toggle)) = clicked {
        ends::switch(session, target, toggle);
    }
    if let Some(place) = response.dropped {
        match layout {
            Layout::Collections => {
                drag::apply(session, &view.rows, view.current().dragged(), place, link);
            }
            Layout::Objects => {}
            Layout::Layers => {
                // Kept aside while the list's rows are read: taking it allocates nothing.
                let mut moving = core::mem::take(&mut view.moving);
                stacks::apply(
                    session,
                    &view.rows,
                    &mut moving,
                    view.current().dragged(),
                    (place, inside),
                );
                view.moving = moving;
            }
        }
    }
    if let Some(press) = response.context_menu {
        view.menu.open(press, &view.rows, capabilities);
    }
    let chosen = menu::show(
        ui,
        id,
        view,
        (session, capabilities),
        editor,
        &style,
        window,
    );
    if !pointer_over || view.current().renaming().is_some() {
        return chosen;
    }
    if ui.triggered(&SHOW_ACTIVE) {
        edit::show_active(view, session.document());
    }
    edit::fold_all(view, ui.triggered(&FOLD_ALL), ui.triggered(&UNFOLD_ALL));
    chosen
}

/// Which document an Outliner's rows are built for.
#[derive(Clone, Copy, Debug)]
struct Built {
    /// Its generation: another document, or the same opened again, shows anew.
    generation: u64,
    /// When it was made, `0` for one never saved: what saved folds are of.
    created: u64,
}

/// Builds the rows again when `document` ([`Built`]), its outline, the mode or the filter's
/// collections changed, works out their marks again when anything else did, lists them again
/// when what the filter, the search or `pages` keep changed, and follows the session's
/// selection when it changed: what the rows listed hold, by kind, is counted again then.
fn refresh(view: &mut View, document: &Document, of: Built, pages: Option<&[NodeId]>) {
    let Built {
        generation,
        created,
    } = of;
    // Another generation: what was folded or scrolled is made anew (another document's ids
    // start again, and so would its rows' keys). The folds wait as saved ones do: they apply
    // again where the same document builds a list, and another document saved drops them.
    if view.built.is_some_and(|(shown, ..)| shown != generation) {
        view.restored = Layout::ALL.map(|layout| view.folds(layout));
        view.list = ListState::new();
        view.flat = ListState::new();
        view.layers = ListState::new();
        view.found = ListState::new();
        view.met = Default::default();
        view.resets += 1;
        view.menu.close();
    }
    view.created = created;
    let layout = view.layout();
    let built = (generation, document.outline_revision(), layout);
    if view.built != Some(built) {
        view.rows.build(document, layout);
        view.moving.forget();
        view.built = Some(built);
        view.styled = Some(document.revision());
        view.listed = None;
        // Rows gone for good leave the folds and the selection of the lists of these rows; the
        // selection follows again. The other layouts' lists keep their own until they show
        // again.
        let View {
            list,
            flat,
            layers,
            found,
            rows,
            met,
            restored,
            ..
        } = &mut *view;
        let list = match layout {
            Layout::Collections => list,
            Layout::Objects => flat,
            Layout::Layers => layers,
        };
        list.retain(|key| rows.of(key).is_some());
        // Saved folds apply once, where their document first builds this list; another
        // document saved drops them, one never saved lets them wait.
        let index = layout.index();
        let saved = if created == 0 {
            None
        } else {
            restored[index]
                .take()
                .filter(|folds| folds.created == created)
        };
        match saved {
            Some(folds) => met[index].restore(list, rows, &folds),
            None => met[index].fold_new(list, rows),
        }
        found.retain(|key| rows.of(key).is_some());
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

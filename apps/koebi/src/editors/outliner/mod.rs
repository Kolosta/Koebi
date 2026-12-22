//! The Outliner: the document as a tree of rows, in its Collections mode ([`rows`]), edited in
//! place ([ADR 0032]).
//!
//! - **Rows** come from the document, built again only when it changes: the project, its
//!   collections and their members, the objects in none, the pages. Hidden rows are dimmed,
//!   and what lies inside them; the active object's rows carry a dot.
//! - **The selection is the session's**, shared with every editor: a click selects, Ctrl
//!   toggles, Shift selects a range from the active row, Alt adds a row and leaves the active
//!   one; a click below the rows deselects; a right click leaves the selection as it is. An
//!   object's rows are selected together. What another editor selects shows here at once.
//! - **Each row's end** holds its toggles: the eye of an object or a collection, and whether a
//!   collection's members can be selected. Each click is one undo step.
//! - **Renaming** in place: a double click on an object, a collection or a page; Enter keeps
//!   the name, Escape the old one. A name is one undo step.
//! - **Keys** where the pointer is over an Outliner: Delete ([`crate::operations::outliner`]),
//!   Numpad . shows the active object's row in the middle, fold and unfold all, and the list's
//!   own (arrows, Ctrl+A).
//!
//! Each Outliner keeps its own folds and scroll position ([`View`]).
//!
//! [ADR 0032]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0032-editing-across-editors.md

pub(crate) mod rows;
#[cfg(test)]
mod tests;

use koebi_core::input::Key;
use koebi_core::{Color, Rect, Vec2};
use koebi_design::{DesignSystem, Resolve};
use koebi_doc::session::Owner;
use koebi_doc::{ColorTag, Document, Selection, Session, ops};
use koebi_i18n::{n_, tr};
use koebi_input::{ActionDef, ActionGroup, ActionKind, Condition, Context, Hint, Shortcut};
use koebi_tokens::component;
use koebi_ui::{ListDelegate, ListItem, ListOptions, ListState, TreeGuide, Ui, WidgetId};
use koebi_workspace::EditorId;

use rows::{Guide, Kind, Row, Rows, Target};

/// The toggles at the rows' ends, under the list's id: a number the list's own parts do not
/// use ("ends").
const ENDS: u64 = u64::from_le_bytes(*b"ends\0\0\0\0");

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

/// What one Outliner keeps: its rows and the list's state, its folds, selection and scroll.
#[derive(Clone, Debug, Default)]
pub(crate) struct View {
    /// The list: folds, the selection of its rows, the active row, the scroll position.
    pub(crate) list: ListState,
    rows: Rows,
    /// The document generation and outline revision the rows were built from.
    built: Option<(u64, u64)>,
    /// The document revision the rows' hidden and dimmed marks were worked out at.
    styled: Option<u64>,
    /// The document generation and focus revision the list's selection follows.
    synced: Option<(u64, u64)>,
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

/// A toggle at the end of a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Toggle {
    /// Its eye.
    Visible,
    /// Whether a collection's members can be selected.
    Selectable,
}

/// Draws the toggles at the rows' ends, and keeps the one clicked.
struct Ends<'a> {
    rows: &'a Rows,
    document: &'a Document,
    style: Style,
    id: WidgetId,
    clicked: Option<(Target, Toggle)>,
}

impl Ends<'_> {
    /// The toggle `toggle` of `row` in the slot `slot`, `on` or off, drawn and clicked. A
    /// toggle a link drives (`driven`) shows it, and takes clicks without changing.
    #[allow(clippy::too_many_arguments, reason = "a toggle's state and place")]
    fn toggle(
        &mut self,
        ui: &mut Ui<'_>,
        row: &Row,
        toggle: Toggle,
        on: bool,
        driven: bool,
        slot: Rect,
    ) {
        let id = self.id.with(row.key).with(toggle as u64);
        let response = ui.interact(id, slot);
        let clicked = response.clicked && !driven;
        // Drawn as the click leaves it: the switch applies after the frame.
        let on = on != clicked;
        let icon = match (toggle, on) {
            (Toggle::Visible, true) => koebi_icons::actions::EYE,
            (Toggle::Visible, false) => koebi_icons::actions::EYE_CLOSED,
            (Toggle::Selectable, _) => koebi_icons::tools::SELECT,
        };
        let color = match (on, response.hovered && !driven) {
            _ if driven => self.style.toggle_off,
            (_, true) => self.style.toggle_hover,
            (true, false) => self.style.toggle,
            (false, false) => self.style.toggle_off,
        };
        let size = ui.styles().icon.size;
        let half = Vec2::splat(size * 0.5);
        let center = slot.center();
        ui.icon(
            Rect::from_min_max(center - half, center + half),
            icon,
            color,
        );
        if clicked {
            self.clicked = Some((row.target, toggle));
        }
    }
}

impl ListDelegate for Ends<'_> {
    fn row_end(&mut self, ui: &mut Ui<'_>, item: &ListItem<'_>, rect: Rect) -> f32 {
        let Some(&row) = self.rows.of(item.id) else {
            return 0.0;
        };
        // One square slot per toggle, from the end: the eye last, so that eyes line up.
        let side = rect.height();
        let slot = |index: f32| {
            Rect::from_min_max(
                Vec2::new(rect.max.x - side * (index + 1.0), rect.min.y),
                Vec2::new(rect.max.x - side * index, rect.max.y),
            )
        };
        match row.target {
            Target::Object(object) => {
                let Some(shown) = ops::visibility(self.document, object) else {
                    return 0.0;
                };
                // A link drives it: the eye shows it open and dimmed, and changes nothing.
                let visible = shown.visible || shown.linked;
                self.toggle(ui, &row, Toggle::Visible, visible, shown.linked, slot(0.0));
                side * 2.0
            }
            Target::Collection(id) => {
                let Some(collection) = self.document.collections().get(id) else {
                    return 0.0;
                };
                let (visible, selectable) = (collection.visible, collection.selectable);
                self.toggle(ui, &row, Toggle::Visible, visible, false, slot(0.0));
                self.toggle(ui, &row, Toggle::Selectable, selectable, false, slot(1.0));
                side * 2.0
            }
            Target::Project | Target::Page(_) => 0.0,
        }
    }
}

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

/// Fills `items` with the rows of `rows`: the active object's carry a dot.
fn items<'a>(rows: &'a Rows, selection: &Selection, style: &Style, items: &mut Vec<ListItem<'a>>) {
    items.clear();
    let active = selection.active();
    items.extend(rows.rows().iter().map(|row| {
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
            .with_depth(row.depth)
            .with_guide(guide)
            .with_dimmed(row.dimmed)
            .with_dot(matches!(row.target, Target::Object(object) if Some(object) == active));
        match icon_of(row.kind, style) {
            (icon, Some(color)) => item.with_tinted_icon(icon, color),
            (icon, None) => item.with_icon(icon),
        }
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
        self::items(&view.rows, document.selection(), &style, &mut rows);
        let mut ends = Ends {
            rows: &view.rows,
            document,
            style,
            id: id.with(ENDS),
            clicked: None,
        };
        let list = &mut view.list;
        let response = ui.zone(rect, OUTLINER, |ui| {
            ui.list(id, rect, list, &rows, &OPTIONS, &mut ends)
        });
        (response, ends.clicked)
    };
    *items = super::recycle(rows);

    if let Some(key) = response.renamed {
        rename(view, session, key);
    }
    if let Some(key) = response.double_clicked
        && let Some(row) = view.rows.of(key)
        && row.target != Target::Project
    {
        let name = view.rows.name(row);
        view.list.rename(key, name);
    }
    if response.selection_changed {
        select(view, session, editor, response.clicked);
    }
    if let Some((target, toggle)) = clicked {
        switch(session, target, toggle);
    }
    if !pointer_over || view.list.renaming().is_some() {
        return;
    }
    if ui.triggered(&SHOW_ACTIVE) {
        show_active(view, session.document());
    }
    fold_all(view, ui.triggered(&FOLD_ALL), ui.triggered(&UNFOLD_ALL));
}

/// Builds the rows again when the document's outline changed, works out their marks again when
/// anything else did, and follows the session's selection when it changed.
fn refresh(view: &mut View, document: &Document, generation: u64) {
    // Another document: what this one folded or scrolled means nothing there (its ids start
    // again, and so would its rows' keys).
    if view.built.is_some_and(|(shown, _)| shown != generation) {
        view.list = ListState::new();
    }
    let built = (generation, document.outline_revision());
    if view.built != Some(built) {
        view.rows.build(document);
        view.built = Some(built);
        view.styled = Some(document.revision());
        // Rows gone for good leave the folds and the selection; the selection follows again.
        let rows = &view.rows;
        view.list.retain(|key| rows.of(key).is_some());
        view.synced = None;
    } else if view.styled != Some(document.revision()) {
        view.rows.restyle(document);
        view.styled = Some(document.revision());
    }
    let synced = (generation, document.focus_revision());
    if view.synced != Some(synced) {
        follow(view, document.selection());
        view.synced = Some(synced);
    }
}

/// Selects the rows of what `selection` holds: every row of a selected object or collection.
/// The active row stays when it shows what is selected; else the active object's first row.
fn follow(view: &mut View, selection: &Selection) {
    let View { list, rows, .. } = view;
    let active = list.active();
    list.clear_selection();
    for row in rows.rows() {
        let selected = match row.target {
            Target::Object(object) => selection.contains(object),
            Target::Collection(collection) => selection.contains_collection(collection),
            Target::Project | Target::Page(_) => false,
        };
        if selected {
            list.set_selected(row.key, true);
        }
    }
    let shows = |key: u64| {
        rows.of(key).is_some_and(|row| match row.target {
            Target::Object(object) => selection.active() == Some(object),
            Target::Collection(collection) => {
                selection.active().is_none() && selection.contains_collection(collection)
            }
            Target::Project | Target::Page(_) => false,
        })
    };
    let active = active.filter(|&key| shows(key)).or_else(|| {
        let object = selection.active()?;
        rows.rows()
            .iter()
            .find(|row| row.target == Target::Object(object))
            .map(|row| row.key)
    });
    if active.is_some() {
        list.set_active(active);
    }
}

/// Makes the session's selection what the list's rows say: their objects and collections, the
/// active row's object active. A page's row makes it the active page. A row `clicked` left
/// deselected deselects what it shows, with its other rows (an object in two collections).
fn select(view: &mut View, session: &mut Session, editor: EditorId, clicked: Option<u64>) {
    // Whatever happens, the rows show the session's selection from the next frame: an object's
    // rows together, a row the session does not take (a page, the project) not selected.
    view.synced = None;
    let previous = session.document().selection().clone();
    let mut selection = previous.clone();
    selection.clear();
    let list = &view.list;
    let dropped = clicked
        .filter(|&key| !list.is_selected(key))
        .and_then(|key| view.rows.of(key))
        .map(|row| row.target);
    let mut objects = Vec::new();
    for row in view.rows.rows() {
        if !list.is_selected(row.key) || Some(row.target) == dropped {
            continue;
        }
        match row.target {
            Target::Object(object) => objects.push(object),
            Target::Collection(collection) => selection.select_collection(collection),
            Target::Project | Target::Page(_) => {}
        }
    }
    // The objects selected before keep their order; new ones follow in the rows' order.
    let mut sorted = objects.clone();
    sorted.sort_unstable();
    selection.extend(
        previous
            .objects()
            .iter()
            .copied()
            .filter(|object| sorted.binary_search(object).is_ok()),
    );
    selection.extend(objects);
    let active = list.active().and_then(|key| view.rows.of(key));
    // The active object stays while its rows stay selected.
    let kept = previous
        .active()
        .filter(|&object| selection.contains(object));
    match active.map(|row| row.target) {
        Some(Target::Object(object)) => {
            let shown = Some(object).filter(|&object| selection.contains(object));
            selection.set_active(shown.or(kept));
        }
        Some(Target::Page(page)) => {
            selection.set_page(Some(page));
            selection.set_active(kept);
        }
        Some(Target::Collection(_) | Target::Project) | None => selection.set_active(kept),
    }
    if previous != selection {
        // Refused while another editor's gesture holds the session: the rows show its
        // selection again.
        let _ = session.select(owner(editor), selection);
    }
}

/// The name the list kept for row `key`, given to what it shows, in one undo step. An empty
/// name, or the same, changes nothing.
fn rename(view: &View, session: &mut Session, key: u64) {
    let Some(row) = view.rows.of(key) else {
        return;
    };
    let name = view.list.rename_text().trim();
    if name.is_empty() || name == view.rows.name(row) {
        return;
    }
    let renamed = match row.target {
        Target::Object(node) | Target::Page(node) => {
            session.run(n_!("Rename"), |document| ops::rename(document, node, name))
        }
        Target::Collection(collection) => session.run(n_!("Rename Collection"), |document| {
            ops::rename_collection(document, collection, name)
        }),
        Target::Project => return,
    };
    if let Err(error) = renamed {
        koebi_core::warn!("the row could not be renamed: {error:?}");
    }
}

/// Switches `toggle` of `target`, in one undo step.
fn switch(session: &mut Session, target: Target, toggle: Toggle) {
    let document = session.document();
    let switched = match (target, toggle) {
        (Target::Object(object), Toggle::Visible) => {
            let Some(shown) = ops::visibility(document, object) else {
                return;
            };
            if shown.linked {
                return;
            }
            let label = if shown.visible {
                n_!("Hide")
            } else {
                n_!("Show")
            };
            session.run(label, |document| {
                ops::set_visible(document, object, !shown.visible)
            })
        }
        (Target::Collection(id), toggle) => {
            let Some(collection) = document.collections().get(id) else {
                return;
            };
            let (visible, selectable) = (collection.visible, collection.selectable);
            match toggle {
                Toggle::Visible => {
                    let label = if visible {
                        n_!("Hide Collection")
                    } else {
                        n_!("Show Collection")
                    };
                    session.run(label, |document| {
                        ops::set_collection_visible(document, id, !visible)
                    })
                }
                Toggle::Selectable => {
                    let label = if selectable {
                        n_!("Make Collection Unselectable")
                    } else {
                        n_!("Make Collection Selectable")
                    };
                    session.run(label, |document| {
                        ops::set_collection_selectable(document, id, !selectable)
                    })
                }
            }
        }
        (Target::Object(_) | Target::Project | Target::Page(_), _) => return,
    };
    if let Err(error) = switched {
        koebi_core::warn!("the toggle could not switch: {error:?}");
    }
}

/// Unfolds the rows above the active object's first row and scrolls it to the middle, active
/// in the list.
fn show_active(view: &mut View, document: &Document) {
    let Some(object) = document.selection().active() else {
        return;
    };
    let rows = view.rows.rows();
    let Some(at) = rows
        .iter()
        .position(|row| row.target == Target::Object(object))
    else {
        return;
    };
    // Its ancestors: the last row above it at each lower depth.
    let mut depth = rows[at].depth;
    for row in rows[..at].iter().rev() {
        if row.depth < depth {
            view.list.set_folded(row.key, false);
            depth = row.depth;
        }
    }
    view.list.set_active(Some(rows[at].key));
    view.list.center(rows[at].key);
}

/// Folds every row that holds others (but the project) when `fold` was triggered and one is
/// unfolded, unfolds them when `unfold` was and all are folded: each action acts under its
/// condition, which excludes the other's, so that given one key the two fold what is
/// unfolded, then unfold it again.
fn fold_all(view: &mut View, fold: bool, unfold: bool) {
    if !fold && !unfold {
        return;
    }
    let rows = view.rows.rows();
    let holds = |index: usize| {
        rows.get(index + 1)
            .is_some_and(|next| next.depth > rows[index].depth)
            && rows[index].target != Target::Project
    };
    let unfolded =
        (0..rows.len()).any(|index| holds(index) && !view.list.is_folded(rows[index].key));
    let fold = unfolded && fold;
    if fold || (!unfolded && unfold) {
        for index in (0..rows.len()).filter(|&index| holds(index)) {
            view.list.set_folded(rows[index].key, fold);
        }
    }
}

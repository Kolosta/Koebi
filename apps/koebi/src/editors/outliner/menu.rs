//! The Outliner's context menus, which the right button opens over a row or the empty space:
//! what they list follows what lies under the pointer, and the right click selects nothing.
//!
//! - **A collection:** *Add Collection* inside it, *Rename*, *Icon Color ▸*, *Delete* (the
//!   collections and objects it holds move up to its parent), *Delete Hierarchy* (the
//!   collections inside it go with it, and the objects only they hold).
//! - **An object:** *Select* and *Deselect* it; *Cut*, *Copy*, *Paste*, *Duplicate* and
//!   *Delete*, as their keys do; *Move to Collection ▸*, out of every other; *Remove from
//!   Collections*; *New Collection from Selection*, beside the row; *Unparent*, each keeping
//!   its place.
//!   What an object holds (its paints and marks) opens its object's menu.
//! - **An instance's linked data:** *Select Original*, what it shows; *Select Linked*, that and
//!   every instance showing it; *Make Single*, the instance an object of its own.
//! - **A page:** *Define Preview ▸ Whole Page*, *Rename*, *Resize ▸*, *Clip Contents to Page*,
//!   as its name in a viewport offers.
//! - **The project and the empty space:** *Add Collection* at the top.
//!
//! A choice acts on the row right-clicked, and on the selected ones of its kind when it is one
//! of them ([`act`]). Each choice is one undo step, but an operation of the selection on an
//! object right-clicked that is not selected: it selects the object alone first, a step of its
//! own, as a click would. A new collection's name is typed at once. What cannot run now is
//! dimmed. Each kind of menu opens over the item it chose last, never over another kind's.

mod act;

use koebi_core::{Color, Rect};
use koebi_doc::kinds::page;
use koebi_doc::{CollectionId, ColorTag, Document, Mode, NodeId, Session, ops, transforms};
use koebi_i18n::{n_, nc_, tr, trc};
use koebi_input::ActionDef;
use koebi_ui::{ListContextMenu, MenuItem, MenuItems, MenuState, Ui, WidgetId};
use koebi_workspace::EditorId;

use super::rows::{Rows, Target};
use super::{Style, View};
use crate::editors::viewport::Chosen;
use crate::editors::viewport::pages::SIZES;
use crate::operations::object::DELETE;
use crate::operations::object::copies::{COPY, CUT, DUPLICATE, PASTE};
use crate::operations::polls;

/// What a menu was opened over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum On {
    /// The empty space below the rows.
    Background,
    /// The project's row.
    Project,
    /// A collection's row, with its key.
    Collection(CollectionId, u64),
    /// An object's row, with the collection it lies in (`None`: the project).
    Object(NodeId, Option<CollectionId>),
    /// A page's row, with its key.
    Page(NodeId, u64),
    /// An instance's linked data: the instance, and the object it shows.
    Linked(NodeId, NodeId),
}

/// An entry of a menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entry {
    /// The menu's title (a message to translate).
    Title(&'static str),
    /// A line between groups.
    Separator,
    /// A new collection, inside the one right-clicked or at the top.
    AddCollection,
    /// The row renamed in place.
    Rename,
    /// *Icon Color ▸*: the collections' color tags.
    IconColor,
    /// The collections removed, what they hold moved up.
    Delete,
    /// The collections removed with what they hold.
    DeleteHierarchy,
    /// The object selected, the active one staying.
    Select,
    /// The object deselected.
    Deselect,
    /// The operation of an action on the selection: the object right-clicked is selected alone
    /// first when it is not selected.
    Selection(&'static ActionDef),
    /// The operation of an action on nothing selected: *Paste*.
    Operation(&'static ActionDef),
    /// *Move to Collection ▸*: the objects out of every collection but the one chosen.
    MoveTo,
    /// The objects out of every collection.
    RemoveFromCollections,
    /// A new collection holding the objects, out of every other.
    NewCollection,
    /// The objects' parents cleared, each keeping its place.
    Unparent,
    /// *Define Preview ▸ Whole Page / Zone…*.
    DefinePreview,
    /// *Resize ▸*: the sizes a page takes.
    Resize,
    /// Whether the page's content shows only inside it.
    Clip,
    /// The object an instance shows selected alone.
    SelectOriginal,
    /// The object an instance shows selected, with every instance showing it.
    SelectLinked,
    /// The instances made objects of their own.
    MakeSingle,
}

/// The menu of a collection.
static COLLECTION: [Entry; 7] = [
    Entry::Title(n_!("Collection")),
    Entry::AddCollection,
    Entry::Rename,
    Entry::IconColor,
    Entry::Separator,
    Entry::Delete,
    Entry::DeleteHierarchy,
];

/// The menu of an object.
static OBJECT: [Entry; 15] = [
    Entry::Title(n_!("Object")),
    Entry::Select,
    Entry::Deselect,
    Entry::Separator,
    Entry::Selection(&CUT),
    Entry::Selection(&COPY),
    Entry::Operation(&PASTE),
    Entry::Selection(&DUPLICATE),
    Entry::Selection(&DELETE),
    Entry::Separator,
    Entry::MoveTo,
    Entry::RemoveFromCollections,
    Entry::NewCollection,
    Entry::Separator,
    Entry::Unparent,
];

/// The menu of a page.
static PAGE: [Entry; 5] = [
    Entry::Title(n_!("Page")),
    Entry::DefinePreview,
    Entry::Rename,
    Entry::Resize,
    Entry::Clip,
];

/// The context of the linked data's choices: Edit mode has a *Select Linked* of its own.
const LINKED_DATA: &str = "linked data";

/// The names of the linked data's choices, in [`LINKED_DATA`].
const SELECT_ORIGINAL: &str = nc_!("linked data", "Select Original");
const SELECT_LINKED: &str = nc_!("linked data", "Select Linked");
const MAKE_SINGLE: &str = nc_!("linked data", "Make Single");

/// The menu of an instance's linked data.
static LINKED: [Entry; 4] = [
    Entry::Title(n_!("Linked Data")),
    Entry::SelectOriginal,
    Entry::SelectLinked,
    Entry::MakeSingle,
];

/// The menu of the project's row.
static PROJECT: [Entry; 2] = [Entry::Title(n_!("Project")), Entry::AddCollection];

/// The menu of the empty space.
static BACKGROUND: [Entry; 2] = [Entry::Title(n_!("Outliner")), Entry::AddCollection];

/// The most items a menu has.
const MOST: usize = OBJECT.len();

const _: () = assert!(
    COLLECTION.len() <= MOST
        && PAGE.len() <= MOST
        && LINKED.len() <= MOST
        && PROJECT.len() <= MOST
        && BACKGROUND.len() <= MOST,
    "every menu fits the items kept for it"
);

/// The tags *Icon Color* offers, with their names (messages to translate).
const TAGS: [(ColorTag, &str); 9] = [
    (ColorTag::None, n_!("None")),
    (ColorTag::Red, n_!("Red")),
    (ColorTag::Orange, n_!("Orange")),
    (ColorTag::Yellow, n_!("Yellow")),
    (ColorTag::Green, n_!("Green")),
    (ColorTag::Blue, n_!("Blue")),
    (ColorTag::Violet, n_!("Violet")),
    (ColorTag::Pink, n_!("Pink")),
    (ColorTag::Brown, n_!("Brown")),
];

/// The most steps a collection of *Move to Collection* lies in: deeper ones line up there.
const MOST_INDENT: u8 = 8;

/// How many kinds of menus there are.
const KINDS: usize = 6;

/// The kind of menu opened over `on`, which keeps its own state: each opens over the item it
/// chose last.
const fn kind(on: On) -> usize {
    match on {
        On::Background => 0,
        On::Project => 1,
        On::Collection(..) => 2,
        On::Object(..) => 3,
        On::Page(..) => 4,
        On::Linked(..) => 5,
    }
}

/// The entries of the menu opened over `on`.
fn entries(on: On) -> &'static [Entry] {
    match on {
        On::Background => &BACKGROUND,
        On::Project => &PROJECT,
        On::Collection(..) => &COLLECTION,
        On::Object(..) => &OBJECT,
        On::Page(..) => &PAGE,
        On::Linked(..) => &LINKED,
    }
}

/// An Outliner's context menu, kept between frames: one is open at a time.
#[derive(Clone, Debug, Default)]
pub(crate) struct ContextMenu {
    /// The state of each kind of menu ([`kind`]): what one chose last means nothing to
    /// another, whose items differ.
    menus: [MenuState; KINDS],
    /// What it was opened over, while it is open.
    on: Option<On>,
    /// The collections *Move to Collection* lists, depth first as the rows, each with how deep
    /// it lies.
    collections: Vec<(CollectionId, u8)>,
    /// The outline revision [`ContextMenu::collections`] were listed at.
    listed: Option<u64>,
    /// The items of *Move to Collection*, kept from frame to frame.
    items: MenuItems,
    /// A collection a choice added: its row is renamed once it is built.
    pub(super) added: Option<CollectionId>,
}

impl ContextMenu {
    /// Whether it is open.
    #[cfg(test)]
    pub(crate) fn is_open(&self) -> bool {
        self.on.is_some_and(|on| self.menus[kind(on)].is_open())
    }

    /// The item under the pointer or the keys in the innermost menu open.
    #[cfg(test)]
    pub(crate) fn highlighted(&self) -> Option<usize> {
        self.menus[kind(self.on?)].highlighted()
    }

    /// The title of the menu open (its message), while one is.
    #[cfg(test)]
    pub(crate) fn title(&self) -> Option<&'static str> {
        let on = self.on.filter(|_| self.is_open())?;
        match entries(on).first() {
            Some(Entry::Title(title)) => Some(title),
            _ => None,
        }
    }

    /// Opens the menu `press` asks for, over what `rows` show there.
    pub(super) fn open(&mut self, press: ListContextMenu, rows: &Rows) {
        let on = match press.row.and_then(|key| rows.of(key)) {
            None => On::Background,
            Some(row) => match row.target {
                Target::Project => On::Project,
                Target::Collection(collection) => On::Collection(collection, row.key),
                // What an object holds stands for it.
                Target::Object(object)
                | Target::Paint { object, .. }
                | Target::Mark { object, .. } => {
                    let within =
                        rows.at(row.container)
                            .and_then(|container| match container.target {
                                Target::Collection(collection) => Some(collection),
                                _ => None,
                            });
                    On::Object(object, within)
                }
                Target::Linked { instance, source } => On::Linked(instance, source),
                Target::Page(page) => On::Page(page, row.key),
            },
        };
        if let Some(open) = self.on.filter(|open| kind(*open) != kind(on)) {
            self.menus[kind(open)].close();
        }
        self.on = Some(on);
        self.listed = None;
        self.menus[kind(on)].open_at_pointer(press.at);
    }

    /// Closes it: another document shows.
    pub(super) fn close(&mut self) {
        if let Some(open) = self.on {
            self.menus[kind(open)].close();
        }
        self.on = None;
        self.added = None;
    }
}

/// Whether what `on` names is still in `document`.
fn exists(on: On, document: &Document) -> bool {
    match on {
        On::Background | On::Project => true,
        On::Collection(collection, _) => document.collections().get(collection).is_some(),
        On::Object(node, _) | On::Page(node, _) => document.graph().node(node).is_some(),
        // Made single, or showing another: its menu means nothing.
        On::Linked(instance, source) => ops::source_of(document, instance) == Some(source),
    }
}

/// The objects a choice on `object`'s row acts on, those the document holds: the selected ones
/// when it is one of them, else it alone.
fn objects(session: &Session, object: NodeId) -> impl Iterator<Item = NodeId> + '_ {
    let selection = session.selection();
    let (selected, alone) = if selection.contains(object) {
        (selection.objects(), None)
    } else {
        (&[][..], Some(object))
    };
    let graph = session.document().graph();
    selected
        .iter()
        .copied()
        .chain(alone)
        .filter(move |&object| graph.node(object).is_some())
}

/// The collections a choice on `collection`'s row acts on, those the document holds: the
/// selected ones when it is one of them, else it alone.
fn collections(
    session: &Session,
    collection: CollectionId,
) -> impl Iterator<Item = CollectionId> + '_ {
    let selection = session.selection();
    let (selected, alone) = if selection.contains_collection(collection) {
        (selection.collections(), None)
    } else {
        (&[][..], Some(collection))
    };
    let all = session.document().collections();
    selected
        .iter()
        .copied()
        .chain(alone)
        .filter(move |&collection| all.get(collection).is_some())
}

/// Lists into `out` the collections of `document` depth first, as the rows do, each with how
/// deep it lies.
fn list(out: &mut Vec<(CollectionId, u8)>, document: &Document) {
    fn walk(
        out: &mut Vec<(CollectionId, u8)>,
        all: &koebi_doc::Collections,
        parent: Option<CollectionId>,
        depth: u8,
    ) {
        for collection in all.children(parent) {
            out.push((collection.id, depth));
            // Edits refuse loops: the walk ends with the tree.
            walk(out, all, Some(collection.id), depth.saturating_add(1));
        }
    }
    out.clear();
    walk(out, document.collections(), None, 0);
}

/// The size and the clipping of `page`, when it is a page.
fn page_of(document: &Document, page: NodeId) -> Option<(koebi_geom::Vector, bool)> {
    let node = document.graph().typed::<page::Page>(page)?;
    Some((node.get(page::SIZE), node.get(page::CLIP)))
}

/// `item` with its icon in `color`, when there is one: a tag's swatch.
fn swatch(item: MenuItem<'_>, color: Option<Color>) -> MenuItem<'_> {
    match color {
        Some(color) => item.tinted(color),
        None => item,
    }
}

/// What the items of the menu opened over `on` show.
struct Parts<'a> {
    session: &'a Session,
    on: On,
    /// Whether no gesture is in progress: edits can run.
    free: bool,
    /// Whether the rows list collections: one added shows.
    listing: bool,
    tags: &'a [MenuItem<'a>],
    define: &'a [MenuItem<'a>],
    sizes: &'a [MenuItem<'a>],
    moves: &'a [MenuItem<'a>],
}

impl<'a> Parts<'a> {
    /// The item of `entry`, dimmed when it cannot run now.
    fn item(&self, entry: Entry) -> MenuItem<'a> {
        let (session, free) = (self.session, self.free);
        let object = match self.on {
            On::Object(object, _) => Some(object),
            _ => None,
        };
        let selected = object.is_some_and(|object| session.selection().contains(object));
        let any = |test: &dyn Fn(NodeId) -> bool| {
            object.is_some_and(|object| objects(session, object).any(test))
        };
        let document = session.document();
        let action = |label: &'static str| MenuItem::action(tr(label)).enabled(free);
        match entry {
            Entry::Title(title) => MenuItem::Title(tr(title)),
            Entry::Separator => MenuItem::Separator,
            Entry::AddCollection => action(n_!("Add Collection")).enabled(free && self.listing),
            Entry::Rename => action(n_!("Rename")),
            Entry::IconColor => MenuItem::submenu(tr("Icon Color"), self.tags).enabled(free),
            Entry::Delete => action(n_!("Delete")),
            Entry::DeleteHierarchy => action(n_!("Delete Hierarchy")),
            Entry::Select => action(n_!("Select")).enabled(free && !selected),
            Entry::Deselect => action(n_!("Deselect")).enabled(free && selected),
            Entry::Selection(operation) => {
                // These need something selected in Object mode, which selecting the object
                // gives (a test checks it).
                let runs = if selected {
                    polls(operation, session)
                } else {
                    free && session.mode() == Mode::Object
                };
                MenuItem::action(tr(operation.label)).enabled(runs)
            }
            Entry::Operation(operation) => {
                MenuItem::action(tr(operation.label)).enabled(polls(operation, session))
            }
            Entry::MoveTo => MenuItem::submenu(tr("Move to Collection"), self.moves)
                .enabled(free && !self.moves.is_empty()),
            Entry::RemoveFromCollections => action(n_!("Remove from Collections"))
                .enabled(free && any(&|object| document.collections().of(object).next().is_some())),
            Entry::NewCollection => action(n_!("New Collection from Selection")),
            Entry::Unparent => action(n_!("Unparent")).enabled(
                free && any(&|object| transforms::parent(document.graph(), object).is_some()),
            ),
            Entry::DefinePreview => MenuItem::submenu(tr("Define Preview"), self.define),
            Entry::Resize => MenuItem::submenu(tr("Resize"), self.sizes).enabled(free),
            Entry::Clip => {
                let clipped = match self.on {
                    On::Page(page, _) => page_of(document, page).is_some_and(|(_, clip)| clip),
                    _ => false,
                };
                action(n_!("Clip Contents to Page")).checked(clipped)
            }
            Entry::SelectOriginal => {
                MenuItem::action(trc(LINKED_DATA, SELECT_ORIGINAL)).enabled(free)
            }
            Entry::SelectLinked => MenuItem::action(trc(LINKED_DATA, SELECT_LINKED)).enabled(free),
            Entry::MakeSingle => {
                // Only the instances of a path object become one.
                let single = match self.on {
                    On::Linked(instance, _) => objects(session, instance)
                        .any(|instance| ops::can_make_single(document, instance)),
                    _ => false,
                };
                MenuItem::action(trc(LINKED_DATA, MAKE_SINGLE)).enabled(free && single)
            }
        }
    }
}

/// Shows the menu while it is open, kept inside `window`, and carries out its choice for
/// `editor`. Returns what the window carries out: an operation chosen, which runs as its key's
/// would; the preview zone chosen.
pub(super) fn show(
    ui: &mut Ui<'_>,
    id: WidgetId,
    view: &mut View,
    session: &mut Session,
    editor: EditorId,
    style: &Style,
    window: Rect,
) -> Option<Chosen> {
    let listing = view.filter.collections();
    let context = &mut view.menu;
    let on = context.on?;
    if !context.menus[kind(on)].is_open() {
        context.on = None;
        return None;
    }
    if !exists(on, session.document()) {
        context.close();
        return None;
    }
    let document = session.document();
    let object = matches!(on, On::Object(..));
    // Only an object's menu lists the collections.
    if object && context.listed != Some(document.outline_revision()) {
        list(&mut context.collections, document);
        context.listed = Some(document.outline_revision());
    }
    let entries = entries(on);
    let ContextMenu {
        menus,
        collections,
        items: kept,
        ..
    } = context;
    let menu = &mut menus[kind(on)];
    let folder = koebi_icons::objects::FOLDER;
    let listed = if object { &collections[..] } else { &[] };
    // One item a collection, in the order listed: a choice's index finds its collection.
    let moves =
        listed.iter().map(
            |&(collection, depth)| match document.collections().get(collection) {
                Some(collection) => swatch(
                    MenuItem::action(collection.name.as_str()).icon(folder),
                    style.tag(collection.color),
                )
                .indented(depth.min(MOST_INDENT)),
                None => MenuItem::action("").enabled(false),
            },
        );
    let choice = kept.with(moves, |moves| {
        let tag = match on {
            On::Collection(collection, _) => document.collections().get(collection),
            _ => None,
        }
        .map_or(ColorTag::None, |collection| collection.color);
        let tags: [MenuItem<'_>; TAGS.len()] = core::array::from_fn(|index| {
            let (choice, name) = TAGS[index];
            let item = MenuItem::action(tr(name)).icon(folder);
            swatch(item, style.tag(choice)).radio(choice == tag)
        });
        let define = [
            MenuItem::action(tr("Whole Page")),
            MenuItem::action(tr("Zone\u{2026}")).enabled(false),
        ];
        let size = match on {
            On::Page(page, _) => page_of(document, page).map(|(size, _)| size),
            _ => None,
        };
        let sizes: [MenuItem<'_>; SIZES.len()] = core::array::from_fn(|index| {
            let (label, preset) = SIZES[index];
            let close = size.is_some_and(|size| (preset - size).length() < 1e-6);
            MenuItem::action(tr(label)).radio(close)
        });
        let parts = Parts {
            session,
            on,
            free: session.owner().is_none(),
            listing,
            tags: &tags,
            define: &define,
            sizes: &sizes,
            moves,
        };
        let mut items = [MenuItem::Separator; MOST];
        for (item, &entry) in items.iter_mut().zip(entries) {
            *item = parts.item(entry);
        }
        ui.menu(id.with(MENU), menu, &items[..entries.len()], window)
    })?;
    let (entry, index) = match *choice.path() {
        [entry] => (entries.get(entry).copied()?, None),
        [entry, index, ..] => (entries.get(entry).copied()?, Some(index)),
        [] => return None,
    };
    act::choose(view, session, editor, on, entry, index)
}

/// The id of the menu, beside the list's.
const MENU: u64 = 0x6d65_6e75;

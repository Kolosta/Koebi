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
//! In Layers mode:
//!
//! - **An object:** *Select* and *Deselect* it; *Group* and *Ungroup*, as their keys do; *Blend
//!   Mode ▸*, how it composites in its stack; *Opacity ▸*; *Release*, *Clip to First Child* and
//!   *Reset to Automatic*; *Rename*, *Duplicate* and *Delete*.
//! - **A layer that is no object:** *Rename*.
//! - **A page, an instance's linked data** open the same menus; the empty space opens none.
//!
//! A choice acts on the row right-clicked, and on the selected ones of its kind when it is one
//! of them ([`act`]). Each choice is one undo step, but an operation of the selection on an
//! object right-clicked that is not selected: it selects the object alone first, a step of its
//! own, as a click would. A new collection's name is typed at once. What cannot run now is
//! dimmed. Each kind of menu opens over the item it chose last, never over another kind's.

mod act;
mod entries;

use koebi_core::{Color, Rect};
use koebi_doc::kinds::{group_object, page};
use koebi_doc::ops::Held;
use koebi_doc::{CollectionId, ColorTag, Document, Mode, NodeId, Session, ops, transforms};
use koebi_i18n::{n_, tr, trc};
use koebi_ui::{ListContextMenu, MenuItem, MenuItems, MenuState, Ui, WidgetId};
use koebi_workspace::EditorId;

use super::rows::{Layout, Rows, Target};
use super::{Style, View};
use crate::document::PAGE_SIZES as SIZES;
use crate::editors::blend_modes::{BLEND, BLENDS};
use crate::editors::viewport::Chosen;
use crate::modules::Capabilities;
use crate::operations::polls;
use entries::{
    Entry, HELD, KINDS, LINKED_DATA, MAKE_SINGLE, MOST, OPACITIES, On, RELEASE, SELECT_LINKED,
    SELECT_ORIGINAL, TAGS, entries, kind,
};

/// The most steps a collection of *Move to Collection* lies in: deeper ones line up there.
const MOST_INDENT: u8 = 8;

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

    /// Opens the menu `press` asks for, over what `rows` show there: in Layers mode, none
    /// over the empty space; none over a page when the document's module manages its pages
    /// (`capabilities`).
    pub(super) fn open(&mut self, press: ListContextMenu, rows: &Rows, capabilities: Capabilities) {
        let layers = rows.layout() == Layout::Layers;
        let index = press.row.and_then(|key| rows.index_of(key));
        let on = match index.and_then(|index| Some((index, rows.rows().get(index)?))) {
            None if layers => return,
            None => On::Background,
            Some((index, row)) => match row.target {
                Target::Object(object) if layers => On::Layer(object, row.key),
                // What an object holds stands for it, its object's row for its own: the row
                // renamed.
                Target::Paint { object, .. } | Target::Mark { object, .. } if layers => {
                    let Some(at) = rows.object_row(index) else {
                        return;
                    };
                    On::Layer(object, rows.rows()[at].key)
                }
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
                Target::Page(_) if !capabilities.has_pages => return,
                Target::Page(page) => On::Page(page, row.key),
                Target::Layer(node) => On::Node(node, row.key),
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
        On::Object(node, _) | On::Page(node, _) | On::Layer(node, _) | On::Node(node, _) => {
            document.graph().node(node).is_some()
        }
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

/// Whether `object` is a group.
fn is_group(document: &Document, object: NodeId) -> bool {
    ops::type_of(document, object) == Some(group_object::KIND.id)
}

/// The group whose clip *Clip to First Child* shows, and turns the other way for every group it
/// acts on, from `object`'s row: `object`, or the first group selected with it.
fn clip_group(session: &Session, object: NodeId) -> Option<NodeId> {
    let document = session.document();
    core::iter::once(object)
        .chain(objects(session, object))
        .find(|&object| is_group(document, object))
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
    blends: &'a [MenuItem<'a>],
    opacities: &'a [MenuItem<'a>],
}

impl<'a> Parts<'a> {
    /// The item of `entry`, dimmed when it cannot run now.
    fn item(&self, entry: Entry) -> MenuItem<'a> {
        let (session, free) = (self.session, self.free);
        let object = match self.on {
            On::Object(object, _) | On::Layer(object, _) => Some(object),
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
                // Only an instance showing an object apart from its place becomes one.
                let single = match self.on {
                    On::Linked(instance, _) => objects(session, instance)
                        .any(|instance| ops::can_make_single(document, instance)),
                    _ => false,
                };
                MenuItem::action(trc(LINKED_DATA, MAKE_SINGLE)).enabled(free && single)
            }
            // Only objects in one stack composite there.
            Entry::BlendMode => MenuItem::submenu(tr("Blend Mode"), self.blends)
                .enabled(free && any(&|object| ops::entry_of(document, object).is_some())),
            // An opacity a link drives stays the link's.
            Entry::Opacity => MenuItem::submenu(tr("Opacity"), self.opacities).enabled(
                free && any(&|object| {
                    ops::opacity(document, object).is_some_and(|opacity| !opacity.linked)
                }),
            ),
            Entry::Release => MenuItem::action(trc(HELD, RELEASE)).enabled(
                free && any(&|object| {
                    matches!(
                        ops::held(document, object),
                        Some(Held::Clipped(_) | Held::Mask(_))
                    )
                }),
            ),
            Entry::ClipToFirst => {
                let group = object.and_then(|object| clip_group(session, object));
                action(n_!("Clip to First Child"))
                    .enabled(free && group.is_some())
                    .checked(group.is_some_and(|group| ops::clips_to_first(document, group)))
            }
            Entry::Reset => action(n_!("Reset to Automatic"))
                .enabled(free && any(&|object| ops::is_customized(document, object))),
        }
    }
}

/// Shows the menu while it is open, kept inside `window`, and carries out its choice for
/// `editor`, as the document's module allows (`capabilities`). Returns what the window carries
/// out: an operation chosen, which runs as its key's would; the preview zone chosen.
pub(super) fn show(
    ui: &mut Ui<'_>,
    id: WidgetId,
    view: &mut View,
    (session, capabilities): (&mut Session, Capabilities),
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
        let blend = match on {
            On::Layer(object, _) => ops::entry_of(document, object).map(|entry| entry.blend),
            _ => None,
        };
        let blends: [MenuItem<'_>; BLENDS.len()] = core::array::from_fn(|index| {
            let (mode, label) = BLENDS[index];
            MenuItem::action(trc(BLEND, label)).radio(blend == Some(mode))
        });
        let opacity = match on {
            On::Layer(object, _) => ops::opacity(document, object).map(|opacity| opacity.value),
            _ => None,
        };
        let opacities: [MenuItem<'_>; OPACITIES.len()] = core::array::from_fn(|index| {
            let (value, label) = OPACITIES[index];
            let close = opacity.is_some_and(|opacity| (value - opacity).abs() < 1e-6);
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
            blends: &blends,
            opacities: &opacities,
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
    act::choose(view, (session, capabilities), editor, on, entry, index)
}

/// The id of the menu, beside the list's.
const MENU: u64 = 0x6d65_6e75;

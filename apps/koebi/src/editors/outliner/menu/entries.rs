//! What the Outliner's context menus list: what each was opened over ([`On`]), and the entries
//! of each kind of menu, in Collections mode and in Layers mode.

use koebi_doc::{CollectionId, ColorTag, NodeId};
use koebi_i18n::{n_, nc_};
use koebi_input::ActionDef;

use crate::operations::object::DELETE;
use crate::operations::object::copies::{COPY, CUT, DUPLICATE, PASTE};
use crate::operations::object::hierarchy::{GROUP, UNGROUP};

/// What a menu was opened over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum On {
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
    /// An object's row in Layers mode, with its key.
    Layer(NodeId, u64),
    /// The row of a layer that is no object, with its key.
    Node(NodeId, u64),
}

/// An entry of a menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Entry {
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
    /// *Blend Mode ▸*: how the objects composite in their stacks.
    BlendMode,
    /// *Opacity ▸*: how opaque the objects are.
    Opacity,
    /// The objects clipped or masking out, each above what held it.
    Release,
    /// Whether the groups clip what they hold to their first child.
    ClipToFirst,
    /// The customized clusters made canonical again (Reset to Automatic).
    Reset,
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
pub(super) const LINKED_DATA: &str = "linked data";

/// The names of the linked data's choices, in [`LINKED_DATA`].
pub(super) const SELECT_ORIGINAL: &str = nc_!("linked data", "Select Original");
pub(super) const SELECT_LINKED: &str = nc_!("linked data", "Select Linked");
pub(super) const MAKE_SINGLE: &str = nc_!("linked data", "Make Single");

/// The context of the Layers menu's *Release*: a key's release is another.
pub(super) const HELD: &str = "held layer";

/// The name of *Release*, in [`HELD`].
pub(super) const RELEASE: &str = nc_!("held layer", "Release");

/// The menu of an instance's linked data.
static LINKED: [Entry; 4] = [
    Entry::Title(n_!("Linked Data")),
    Entry::SelectOriginal,
    Entry::SelectLinked,
    Entry::MakeSingle,
];

/// The menu of an object in Layers mode.
static LAYER: [Entry; 16] = [
    Entry::Title(n_!("Layer")),
    Entry::Select,
    Entry::Deselect,
    Entry::Separator,
    Entry::Selection(&GROUP),
    Entry::Selection(&UNGROUP),
    Entry::BlendMode,
    Entry::Opacity,
    Entry::Separator,
    Entry::Release,
    Entry::ClipToFirst,
    Entry::Reset,
    Entry::Separator,
    Entry::Rename,
    Entry::Selection(&DUPLICATE),
    Entry::Selection(&DELETE),
];

/// The menu of a layer that is no object.
static NODE: [Entry; 2] = [Entry::Title(n_!("Layer")), Entry::Rename];

/// The menu of the project's row.
static PROJECT: [Entry; 2] = [Entry::Title(n_!("Project")), Entry::AddCollection];

/// The menu of the empty space.
static BACKGROUND: [Entry; 2] = [Entry::Title(n_!("Outliner")), Entry::AddCollection];

/// The most items a menu has.
pub(super) const MOST: usize = LAYER.len();

const _: () = assert!(
    COLLECTION.len() <= MOST
        && PAGE.len() <= MOST
        && LINKED.len() <= MOST
        && PROJECT.len() <= MOST
        && BACKGROUND.len() <= MOST
        && OBJECT.len() <= MOST
        && NODE.len() <= MOST,
    "every menu fits the items kept for it"
);

/// The tags *Icon Color* offers, with their names (messages to translate).
pub(super) const TAGS: [(ColorTag, &str); 9] = [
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

/// The opacities *Opacity* offers, with their names (messages to translate).
pub(super) const OPACITIES: [(f64, &str); 4] = [
    (1.0, n_!("100 %")),
    (0.75, n_!("75 %")),
    (0.5, n_!("50 %")),
    (0.25, n_!("25 %")),
];

/// How many kinds of menus there are.
pub(super) const KINDS: usize = 8;

/// The kind of menu opened over `on`, which keeps its own state: each opens over the item it
/// chose last.
pub(super) const fn kind(on: On) -> usize {
    match on {
        On::Background => 0,
        On::Project => 1,
        On::Collection(..) => 2,
        On::Object(..) => 3,
        On::Page(..) => 4,
        On::Linked(..) => 5,
        On::Layer(..) => 6,
        On::Node(..) => 7,
    }
}

/// The entries of the menu opened over `on`.
pub(super) fn entries(on: On) -> &'static [Entry] {
    match on {
        On::Background => &BACKGROUND,
        On::Project => &PROJECT,
        On::Collection(..) => &COLLECTION,
        On::Object(..) => &OBJECT,
        On::Page(..) => &PAGE,
        On::Linked(..) => &LINKED,
        On::Layer(..) => &LAYER,
        On::Node(..) => &NODE,
    }
}

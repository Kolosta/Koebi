//! The Node Graph's Add menu (#421), as Blender's: Shift+A ([`ADD`]), or *Add* in the Node Graph
//! menu ([`super::context`]), opens it where the pointer is.
//!
//! - **What it lists:** every kind of node the application knows, by section ([`Section`]):
//!   objects, geometry, modifiers, instancing, paints, composition, values and inspection, each
//!   a submenu, under their translated names. The document's output and pages are left out: a
//!   document has one output, and pages come from the page tools. Inside a node group, the kinds
//!   its graph cannot hold are dimmed: objects and swatch references (ADR 0036).
//! - **Searching:** what is typed goes at once into the search field heading the menu, which
//!   then lists the kinds whose name holds it, each under its section's title.
//! - **Adding:** the node lands under the pointer and follows it until a click puts it down, as
//!   G moves the selected nodes ([`super::moving`]); Escape or the right button removes it
//!   again. It is one undo step, *Add Node*, the node selected alone and active, its object
//!   too in Object mode.

use std::sync::LazyLock;

use koebi_core::input::{Key, ModifierKey};
use koebi_core::{Rect, Vec2};
use koebi_doc::session::Owner;
use koebi_doc::{Family, KindRef, NodeKind, Session, kinds, ops};
use koebi_geom::Point;
use koebi_i18n::{n_, nc_, tr, trc};
use koebi_input::{ActionDef, ActionKind, Hint, Shortcut};
use koebi_ui::{MenuItem, MenuState, Ui, WidgetId};

use super::select::to_graph;
use super::style::Style;
use super::{NODE_GRAPH, View, moving};
use crate::editors::node_names;
use crate::editors::pointer::Follow;

/// Opens the Add menu where the pointer is.
pub(crate) static ADD: ActionDef = ActionDef {
    id: "node-graph.add",
    label: n_!("Add"),
    description: n_!(
        "Opens the Add menu where the pointer is: every kind of node, by section, or found by \
        its name."
    ),
    context: NODE_GRAPH,
    defaults: &[Shortcut::key(Key::A).with(ModifierKey::Shift)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 3)),
};

/// The menu's entry in the Node Graph menu, and the title of its submenu there.
pub(super) const ADD_ENTRY: &str = n_!("Add");

/// A section of the Add menu: a submenu of kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    /// Path, group and instance objects.
    Objects,
    /// Geometry from nothing: path data and shapes.
    Geometry,
    /// What changes a geometry it takes ([`ops::MODIFIERS`]).
    Modifiers,
    /// Copies of a layer.
    Instancing,
    /// Fills and strokes.
    Paints,
    /// Merges, blends, masks and coverages.
    Composition,
    /// Constant values.
    Values,
    /// What shows a value.
    Inspection,
}

impl Section {
    /// Every section, in the menu's order.
    const ALL: [Self; 8] = [
        Self::Objects,
        Self::Geometry,
        Self::Modifiers,
        Self::Instancing,
        Self::Paints,
        Self::Composition,
        Self::Values,
        Self::Inspection,
    ];

    /// Its title (a message to translate in the context of nodes' names, [`SECTION`]).
    const fn title(self) -> &'static str {
        match self {
            Self::Objects => nc_!("node", "Objects"),
            Self::Geometry => nc_!("node", "Geometry"),
            Self::Modifiers => nc_!("node", "Modifiers"),
            Self::Instancing => nc_!("node", "Instancing"),
            Self::Paints => nc_!("node", "Paints"),
            Self::Composition => nc_!("node", "Composition"),
            Self::Values => nc_!("node", "Values"),
            Self::Inspection => nc_!("node", "Inspection"),
        }
    }

    /// The section that lists `kind`; `None` for a kind the menu leaves out.
    fn of(kind: &NodeKind) -> Option<Self> {
        match kind.family {
            Family::Object => Some(Self::Objects),
            Family::Geometry if ops::MODIFIERS.iter().any(|modifier| modifier.id == kind.id) => {
                Some(Self::Modifiers)
            }
            Family::Geometry => Some(Self::Geometry),
            Family::Instancing => Some(Self::Instancing),
            Family::Paint => Some(Self::Paints),
            Family::Composition => Some(Self::Composition),
            Family::Value => Some(Self::Values),
            Family::Inspection => Some(Self::Inspection),
            Family::Document | Family::Page | Family::Group => None,
        }
    }
}

/// The context of the sections' titles, the nodes' names' ([`node_names::NODE`]): apart from
/// the same words elsewhere ("Modifiers", the keys held).
const SECTION: &str = node_names::NODE;

/// How many sections the menu has.
const SECTIONS: usize = Section::ALL.len();

/// The most kinds it lists: every kind of the application.
const MOST: usize = kinds::ALL.len();

/// The most rows a search lists: every kind, each section's title above its own.
const FOUND: usize = MOST + SECTIONS;

/// The Add menu, kept between frames.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct AddMenu {
    menu: MenuState,
}

impl AddMenu {
    /// Whether it is open.
    #[cfg(test)]
    pub(super) fn is_open(&self) -> bool {
        self.menu.is_open()
    }

    /// The menu kept between frames, for the tests to read where it lies and what it shows.
    #[cfg(test)]
    pub(super) const fn menu(&self) -> &MenuState {
        &self.menu
    }

    /// Closes it: another document is shown.
    pub(super) fn stop(&mut self) {
        self.menu.close();
    }
}

/// The kinds the menu lists, found once: they follow from the application's kinds alone.
static LISTED: LazyLock<Listed> = LazyLock::new(Listed::new);

/// The kinds the menu lists, section after section ([`LISTED`]).
pub(super) fn listed() -> &'static Listed {
    &LISTED
}

/// The kinds the menu lists, section after section, each in the order the application declares
/// them.
pub(super) struct Listed {
    kinds: [&'static NodeKind; MOST],
    /// Where each section's kinds start, and where the last one's end.
    starts: [usize; SECTIONS + 1],
}

impl Listed {
    /// Every kind the menu lists, by section.
    fn new() -> Self {
        let mut listed = [kinds::ALL[0]; MOST];
        let mut starts = [0; SECTIONS + 1];
        let mut len = 0;
        for (index, section) in Section::ALL.into_iter().enumerate() {
            starts[index] = len;
            for &kind in kinds::ALL {
                if Section::of(kind) == Some(section) {
                    listed[len] = kind;
                    len += 1;
                }
            }
        }
        starts[SECTIONS] = len;
        Self {
            kinds: listed,
            starts,
        }
    }

    /// The kinds of the section at `index`, in its submenu's order.
    fn of(&self, index: usize) -> &[&'static NodeKind] {
        &self.kinds[self.starts[index]..self.starts[index + 1]]
    }

    /// The kind at `path` of the menu by sections: its section's index, then its own.
    pub(super) fn at(&self, path: &[usize]) -> Option<&'static NodeKind> {
        match *path {
            [section, kind] if section < SECTIONS => self.of(section).get(kind).copied(),
            _ => None,
        }
    }

    /// The items of every kind, section after section, enabled when `adds` adds it ([`Adds`]):
    /// what the sections' submenus ([`Self::sections`]) show.
    pub(super) fn items(&self, adds: Adds) -> [MenuItem<'static>; MOST] {
        let mut items = [MenuItem::Separator; MOST];
        let len = self.starts[SECTIONS];
        for (item, &kind) in items.iter_mut().zip(&self.kinds[..len]) {
            *item = MenuItem::action(node_names::kind_name(kind)).enabled(adds.adds(kind));
        }
        items
    }

    /// The sections, each a submenu of its kinds among `items` ([`Self::items`]).
    pub(super) fn sections<'a>(&self, items: &'a [MenuItem<'a>]) -> [MenuItem<'a>; SECTIONS] {
        let mut sections = [MenuItem::Separator; SECTIONS];
        for (index, section) in Section::ALL.into_iter().enumerate() {
            let kinds = &items[self.starts[index]..self.starts[index + 1]];
            sections[index] = MenuItem::submenu(trc(SECTION, section.title()), kinds);
        }
        sections
    }

    /// What a search of `menu` finds: the kinds whose name holds its text, each section's under
    /// its title, enabled when `adds` adds them.
    fn found(&self, menu: &MenuState, adds: Adds) -> Found {
        let mut found = Found {
            items: [MenuItem::Separator; FOUND],
            kinds: [None; FOUND],
            len: 0,
        };
        for (index, section) in Section::ALL.into_iter().enumerate() {
            let mut is_titled = false;
            for &kind in self.of(index) {
                let name = node_names::kind_name(kind);
                if !menu.finds(name) {
                    continue;
                }
                if !is_titled {
                    found.push(MenuItem::Title(trc(SECTION, section.title())), None);
                    is_titled = true;
                }
                found.push(MenuItem::action(name).enabled(adds.adds(kind)), Some(kind));
            }
        }
        found
    }
}

/// Which kinds the menu adds to the graph an editor shows.
#[derive(Clone, Copy, Debug)]
pub(super) struct Adds {
    /// Whether no gesture holds the document.
    pub(super) is_free: bool,
    /// Whether the graph is a node group's, which holds only some kinds (ADR 0036).
    pub(super) is_in_group: bool,
}

impl Adds {
    /// What the menu of `view` adds while `session` holds the document.
    pub(super) fn of(view: &View, session: &Session) -> Self {
        Self {
            is_free: session.owner().is_none(),
            is_in_group: !view.path.is_empty(),
        }
    }

    /// Whether the menu adds `kind`: while no gesture holds the document, and inside a node
    /// group only a kind its graph can hold.
    pub(super) fn adds(self, kind: &'static NodeKind) -> bool {
        self.is_free && (!self.is_in_group || KindRef::Static(kind).can_lie_in_group())
    }
}

/// What a search found: its rows, and the kind each one adds.
struct Found {
    items: [MenuItem<'static>; FOUND],
    kinds: [Option<&'static NodeKind>; FOUND],
    len: usize,
}

impl Found {
    /// Adds a row, adding `kind` when chosen.
    fn push(&mut self, item: MenuItem<'static>, kind: Option<&'static NodeKind>) {
        self.items[self.len] = item;
        self.kinds[self.len] = kind;
        self.len += 1;
    }
}

/// Opens the Add menu of `view` where the pointer is in `rect` when its action triggers, while
/// the pointer is free and no drag of the editor runs.
pub(super) fn open(ui: &Ui<'_>, view: &mut View, rect: Rect) {
    if !ui.triggered(&ADD)
        || !ui.pointer_is_free()
        || view.selecting.is_dragging()
        || view.cutting.is_cutting()
    {
        return;
    }
    if let Some(point) = ui.pointer().filter(|point| rect.contains(*point)) {
        view.context.stop();
        view.adding.menu.open_at_pointer(point);
    }
}

/// Shows the Add menu of `view` while it is open, kept inside `window`, and begins adding the
/// kind it chose to the graph in `rect` as `owner`'s gesture.
pub(super) fn show(
    ui: &mut Ui<'_>,
    id: WidgetId,
    (view, rect, style): (&mut View, Rect, &Style),
    (session, owner, window): (&mut Session, Owner, Rect),
) {
    if !view.adding.menu.is_open() {
        return;
    }
    let listed = listed();
    let adds = Adds::of(view, session);
    let placeholder = tr("Search");
    let menu = &mut view.adding.menu;
    let chosen = if menu.search().is_empty() {
        let items = listed.items(adds);
        let sections = listed.sections(&items);
        let choice = ui.search_menu(id, menu, &sections, window, placeholder);
        choice.and_then(|choice| listed.at(choice.path()))
    } else {
        let found = listed.found(menu, adds);
        let choice = ui.search_menu(id, menu, &found.items[..found.len], window, placeholder);
        choice.and_then(|choice| found.kinds.get(choice.index()).copied().flatten())
    };
    if let Some(kind) = chosen.filter(|&kind| adds.adds(kind)) {
        add(ui, (view, rect, style), (session, owner), kind);
    }
}

/// Begins adding a node of `kind` to the graph in `rect` as `owner`'s gesture: under the
/// pointer, or the middle of the graph without one, then following the pointer as G moves
/// nodes.
pub(super) fn add(
    ui: &mut Ui<'_>,
    (view, rect, style): (&mut View, Rect, &Style),
    (session, owner): (&mut Session, Owner),
    kind: &'static NodeKind,
) {
    // Within the editor, short of its right and bottom edges, which the pointer's wrapping
    // folds back to the left and the top: a menu goes past them, kept inside the window.
    let pointer = ui.pointer().unwrap_or_else(|| rect.center());
    let inside = |value: f32, min: f32, max: f32| value.min(max - 1.0).max(min);
    let pointer = Vec2::new(
        inside(pointer.x, rect.min.x, rect.max.x),
        inside(pointer.y, rect.min.y, rect.max.y),
    );
    // The pointer on the middle of its header, as wide as the narrowest node.
    let at = to_graph(view, rect, pointer);
    let corner = Point::new(
        f64::from(at.x - style.min_width * 0.5),
        f64::from(at.y - style.header_height * 0.5),
    );
    let follow = Follow::new(pointer);
    if let Some(moving) = moving::add(ui, (view, rect), (session, owner), (kind, corner), follow) {
        view.selecting.start_move(moving);
    }
    // The node, added after the graph was drawn, shows on the next frame.
    ui.request_redraw_after(core::time::Duration::ZERO);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_but_the_documents_and_pages_is_listed_once_in_its_section() {
        let listed = listed();
        let mut seen = Vec::new();
        for (index, section) in Section::ALL.into_iter().enumerate() {
            let kinds = listed.of(index);
            assert!(!kinds.is_empty(), "{section:?}");
            for kind in kinds {
                assert_eq!(Section::of(kind), Some(section), "{}", kind.id);
                seen.push(kind.id);
            }
        }
        let expected: Vec<&str> = (kinds::ALL.iter())
            .filter(|kind| !matches!(kind.family, Family::Document | Family::Page))
            .map(|kind| kind.id)
            .collect();
        seen.sort_unstable();
        let mut sorted = expected.clone();
        sorted.sort_unstable();
        assert_eq!(seen, sorted);
        // Each section's kinds in the order the application declares them.
        for index in 0..SECTIONS {
            let kinds: Vec<&str> = listed.of(index).iter().map(|kind| kind.id).collect();
            let declared: Vec<&str> = (expected.iter().copied())
                .filter(|id| kinds.contains(id))
                .collect();
            assert_eq!(kinds, declared);
        }
        // The modifiers apart from the geometry they change.
        let modifiers: Vec<&str> = listed.of(2).iter().map(|kind| kind.id).collect();
        assert_eq!(
            modifiers,
            [
                kinds::transform_geometry::KIND.id,
                kinds::boolean::KIND.id,
                kinds::offset::KIND.id
            ]
        );
        assert_eq!(listed.at(&[2, 1]), Some(kinds::boolean::KIND));
        assert_eq!(listed.at(&[2, 3]), None);
        assert_eq!(listed.at(&[SECTIONS, 0]), None);
        assert_eq!(listed.at(&[0]), None);
    }

    #[test]
    fn the_sections_submenus_show_their_kinds_named_and_dimmed_while_busy() {
        let listed = listed();
        let busy = Adds {
            is_free: false,
            is_in_group: false,
        };
        let items = listed.items(busy);
        let sections = listed.sections(&items);
        for (index, section) in sections.iter().enumerate() {
            let MenuItem::Submenu(submenu) = section else {
                panic!("{index}: a submenu");
            };
            assert_eq!(submenu.label, trc(SECTION, Section::ALL[index].title()));
            assert_eq!(submenu.items.len(), listed.of(index).len());
            for (item, kind) in submenu.items.iter().zip(listed.of(index)) {
                let MenuItem::Action(action) = item else {
                    panic!("{}: a choice", kind.id);
                };
                assert_eq!(action.label, node_names::kind_name(kind));
                assert!(!action.enabled);
            }
        }
    }

    #[test]
    fn inside_a_node_group_the_kinds_its_graph_cannot_hold_are_dimmed() {
        let listed = listed();
        let inside = Adds {
            is_free: true,
            is_in_group: true,
        };
        let items = listed.items(inside);
        let len = listed.starts[SECTIONS];
        for (item, &kind) in items[..len].iter().zip(&listed.kinds[..len]) {
            let MenuItem::Action(action) = item else {
                panic!("{}: a choice", kind.id);
            };
            let can_lie = KindRef::Static(kind).can_lie_in_group();
            assert_eq!(action.enabled, can_lie, "{}", kind.id);
        }
        // Objects and swatch references are dimmed, the rest is not.
        assert!(!inside.adds(kinds::path_object::KIND));
        assert!(!inside.adds(kinds::swatch::KIND));
        assert!(inside.adds(kinds::boolean::KIND));
        let top = Adds {
            is_in_group: false,
            ..inside
        };
        assert!(top.adds(kinds::path_object::KIND));
        assert!(top.adds(kinds::swatch::KIND));
        // A search, which finds every kind while its text is empty, dims them as well.
        let found = listed.found(&MenuState::default(), inside);
        let rows = found.items[..found.len]
            .iter()
            .zip(&found.kinds[..found.len]);
        let mut dimmed = 0;
        for (item, kind) in rows.filter_map(|(item, kind)| Some((item, (*kind)?))) {
            let MenuItem::Action(action) = item else {
                panic!("{}: a choice", kind.id);
            };
            assert_eq!(
                action.enabled,
                KindRef::Static(kind).can_lie_in_group(),
                "{}",
                kind.id
            );
            dimmed += usize::from(!action.enabled);
        }
        assert!(dimmed > 0);
    }
}

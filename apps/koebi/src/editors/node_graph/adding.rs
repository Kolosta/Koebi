//! The Node Graph's Add menu (#421), as Blender's: Shift+A ([`ADD`]), or *Add* in the Node Graph
//! menu ([`super::context`]), opens it where the pointer is.
//!
//! - **What it lists:** every kind of node the application knows, by section ([`listed`]):
//!   objects, geometry, modifiers, instancing, paints, composition, values and inspection, each
//!   a submenu, under their translated names; then the document's node groups ([`groups`]),
//!   while it has some, each adding a use of its group. The document's output and pages are left
//!   out: a document has one output, and pages come from the page tools. Inside a node group,
//!   what its graph cannot hold is dimmed: objects, swatch references (ADR 0036) and the groups
//!   whose use would hold that graph.
//! - **Searching:** what is typed goes at once into the search field heading the menu, which
//!   then lists the kinds and the groups whose name holds it, each under its section's title.
//! - **Adding:** the node lands under the pointer and follows it until a click puts it down, as
//!   G moves the selected nodes ([`super::moving`]); Escape or the right button removes it
//!   again. It is one undo step, *Add Node*, the node selected alone and active, its object
//!   too in Object mode.

use std::sync::Arc;

use koebi_core::input::{Key, ModifierKey};
use koebi_core::{Rect, Vec2};
use koebi_doc::session::Owner;
use koebi_doc::{Document, Graph, GroupId, KindRef, NodeKind, Session};
use koebi_geom::Point;
use koebi_i18n::{n_, tr};
use koebi_input::{ActionDef, ActionKind, Hint, Shortcut};
use koebi_ui::{MenuItem, MenuItems, MenuState, Ui, WidgetId};

use self::groups::Groups;
pub(super) use self::listed::SECTIONS;
use self::listed::listed;
use super::select::to_graph;
use super::style::Style;
use super::{NODE_GRAPH, View, moving};
use crate::editors::pointer::Follow;

mod groups;
mod listed;

/// Opens the Add menu where the pointer is.
pub(crate) static ADD: ActionDef = ActionDef {
    id: "node-graph.add",
    label: n_!("Add"),
    description: n_!(
        "Opens the Add menu where the pointer is: every kind of node and the document's node \
        groups, by section, or found by their names."
    ),
    context: NODE_GRAPH,
    defaults: &[Shortcut::key(Key::A).with(ModifierKey::Shift)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 3)),
};

/// The menu's entry in the Node Graph menu, and the title of its submenu there.
pub(super) const ADD_ENTRY: &str = n_!("Add");

/// What a row of the menu adds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Choice {
    /// A node of a kind of the application.
    Kind(&'static NodeKind),
    /// A use of one of the document's node groups.
    Group(GroupId),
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

/// The Add menu, kept between frames.
#[derive(Clone, Debug, Default)]
pub(super) struct AddMenu {
    menu: MenuState,
    /// What it lists beyond the kinds, for the Node Graph menu's *Add* as well.
    pub(super) lists: Lists,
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

/// What the menu lists beyond the application's kinds, kept between frames: the document's node
/// groups, and the rows that show them or what a search found.
#[derive(Clone, Debug, Default)]
pub(super) struct Lists {
    groups: Groups,
    rows: MenuItems,
}

impl Lists {
    /// Lists the node groups of `document`, the editor's `generation`, again when it, its
    /// revision, the language or the address `path` of the graph shown changed; nothing
    /// otherwise.
    pub(super) fn refresh(&mut self, (document, generation): (&Document, u64), path: &[GroupId]) {
        self.groups.refresh((document, generation), path);
    }

    /// Calls `show` with the menu's sections, each a submenu: the kinds' then, while the
    /// document has some, the node groups' of `top`, its top graph, enabled as `adds` says.
    pub(super) fn with_sections<R>(
        &mut self,
        top: &Graph,
        adds: Adds,
        show: impl FnOnce(&[MenuItem<'_>]) -> R,
    ) -> R {
        let listed = listed();
        let kinds = listed.items(adds);
        let Self { groups, rows } = self;
        rows.with(groups.items(top, adds.is_free), |groups| {
            let (sections, len) = listed.sections(&kinds, groups);
            show(&sections[..len])
        })
    }

    /// What the item at `path` of the sections' menu ([`Self::with_sections`]) adds, if it can
    /// add it now.
    pub(super) fn chosen(&self, path: &[usize], adds: Adds) -> Option<Choice> {
        match *path {
            [SECTIONS, index] => (self.groups.at(index))
                .filter(|_| adds.is_free)
                .map(Choice::Group),
            _ => (listed().at(path))
                .filter(|&kind| adds.adds(kind))
                .map(Choice::Kind),
        }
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

/// Shows the Add menu of `view` while it is open, kept inside `window`, and begins adding what
/// it chose to the graph in `rect` as `owner`'s gesture.
pub(super) fn show(
    ui: &mut Ui<'_>,
    id: WidgetId,
    (view, rect, style): (&mut View, Rect, &Style),
    (session, owner, window): (&mut Session, Owner, Rect),
) {
    if !view.adding.menu.is_open() {
        return;
    }
    let adds = Adds::of(view, session);
    let document = session.document();
    let top = document.graph();
    let AddMenu { menu, lists } = &mut view.adding;
    lists.refresh((document, view.generation), &view.path);
    let placeholder = tr("Search");
    let chosen = if menu.search().is_empty() {
        let choice = lists.with_sections(top, adds, |sections| {
            ui.search_menu(id, menu, sections, window, placeholder)
        });
        choice.and_then(|choice| lists.chosen(choice.path(), adds))
    } else {
        let found = listed().found(menu, adds);
        lists.groups.search(menu, top);
        let Lists { groups, rows } = lists;
        let kinds = found.rows().iter().copied();
        let choice = rows.with(kinds.chain(groups.found(top, adds.is_free)), |items| {
            ui.search_menu(id, menu, items, window, placeholder)
        });
        choice.and_then(|choice| {
            let index = choice.index();
            match index.checked_sub(found.rows().len()) {
                None => found
                    .kind(index)
                    .filter(|&kind| adds.adds(kind))
                    .map(Choice::Kind),
                Some(index) => (groups.found_at(index))
                    .filter(|_| adds.is_free)
                    .map(Choice::Group),
            }
        })
    };
    if let Some(choice) = chosen {
        add(ui, (view, rect, style), (session, owner), choice);
    }
}

/// Begins adding what `choice` adds to the graph in `rect` as `owner`'s gesture: under the
/// pointer, or the middle of the graph without one, then following the pointer as G moves
/// nodes.
pub(super) fn add(
    ui: &mut Ui<'_>,
    (view, rect, style): (&mut View, Rect, &Style),
    (session, owner): (&mut Session, Owner),
    choice: Choice,
) {
    let kind = match choice {
        Choice::Kind(kind) => KindRef::Static(kind),
        Choice::Group(group) => {
            let Some(used) = session.document().graph().group(group) else {
                return;
            };
            let interface = Arc::clone(&used.interface);
            KindRef::Group { group, interface }
        }
    };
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

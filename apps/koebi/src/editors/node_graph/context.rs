//! The Node Graph's context menu (the right button): what it lists follows what lies under the
//! pointer and the selection.
//!
//! - **On a link**, beside the nodes (its sockets' ends included): the *Link* menu: *Remove
//!   Link*.
//! - **Some node selected:** the *Node* menu: *Select All*, *Deselect All*, *Invert Selection*,
//!   *Toggle Mute*, *Toggle Hidden Sockets*, *Toggle Node Previews*, *Make Group*, *Ungroup*,
//!   *Delete*, *Arrange* (the selected nodes) and *Frame All*.
//! - **No node selected:** the *Node Graph* menu: *Add* ▸, the Add menu's sections
//!   ([`super::adding`]), *Select All*, *Arrange* (every node), *Frame All*, and the bar's
//!   switch, *Show All Unused Sockets*, checked while it shows them.
//!
//! The menu opens through its action ([`CONTEXT_MENU`]), so that the keymap tells it from Cut
//! Links, Ctrl and the right button dragged ([`super::cutting`]), whatever they are bound to.
//! What cannot run now is dimmed. The operations chosen run as their keys would
//! ([`crate::operations::node_graph`]); removing the link, framing and the switch are the
//! editor's own.

use koebi_core::input::MouseButton;
use koebi_core::{Rect, Vec2};
use koebi_doc::session::{Owner, RunError};
use koebi_doc::{Graph, LinkId, Selection, Session, ops};
use koebi_i18n::{n_, tr};
use koebi_input::{ActionDef, ButtonTrigger, Shortcut};
use koebi_ui::{MenuItem, MenuState, Ui, WidgetId};

use super::adding::{self, ADD_ENTRY};
use super::linking::REMOVE_LINK;
use super::select::to_graph;
use super::style::Style;
use super::{FRAME_ALL, NODE_GRAPH, View, framing, links};
use crate::operations::node_graph::{
    ARRANGE, DELETE, DELETE_WITH_INPUTS, DESELECT_ALL, GROUP, MUTE, SELECT_ALL, SELECT_INVERT,
    SHOW_PREVIEWS, SHOW_UNUSED, UNGROUP,
};
use crate::operations::polls;

/// The switch showing every node's unused sockets, as its menu entry and its tooltip say.
pub(super) const SHOW_ALL: &str = n_!("Show All Unused Sockets");

/// Opens the context menu where the pointer is.
pub(crate) static CONTEXT_MENU: ActionDef = ActionDef {
    id: "node-graph.context-menu",
    label: n_!("Context Menu"),
    description: n_!(
        "Opens the menu of what lies under the pointer: the selected nodes, a link or the canvas."
    ),
    context: NODE_GRAPH,
    defaults: &[Shortcut::button(MouseButton::Right, ButtonTrigger::Press)],
    repeats: false,
    when: None,
    hint: None,
};

/// An entry of the context menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entry {
    /// The menu's title (a message to translate).
    Title(&'static str),
    /// A line between groups.
    Separator,
    /// The operation of an action.
    Operation(&'static ActionDef),
    /// Removes the link the menu opened on.
    RemoveLink,
    /// Frames every node, eased.
    FrameAll,
    /// The bar's switch showing every node's unused sockets.
    ShowAll,
    /// The Add menu's sections.
    Add,
}

/// The Node menu: some node selected.
static NODE: [Entry; 17] = [
    Entry::Title(n_!("Node")),
    Entry::Operation(&SELECT_ALL),
    Entry::Operation(&DESELECT_ALL),
    Entry::Operation(&SELECT_INVERT),
    Entry::Separator,
    Entry::Operation(&MUTE),
    Entry::Operation(&SHOW_UNUSED),
    Entry::Operation(&SHOW_PREVIEWS),
    Entry::Separator,
    Entry::Operation(&GROUP),
    Entry::Operation(&UNGROUP),
    Entry::Separator,
    Entry::Operation(&DELETE),
    Entry::Operation(&DELETE_WITH_INPUTS),
    Entry::Separator,
    Entry::Operation(&ARRANGE),
    Entry::FrameAll,
];

/// The Node Graph menu: no node selected.
static GRAPH: [Entry; 8] = [
    Entry::Title(n_!("Node Graph")),
    Entry::Add,
    Entry::Separator,
    Entry::Operation(&SELECT_ALL),
    Entry::Separator,
    Entry::Operation(&ARRANGE),
    Entry::FrameAll,
    Entry::ShowAll,
];

/// The Link menu: on a link.
static LINK: [Entry; 2] = [Entry::Title(n_!("Link")), Entry::RemoveLink];

/// The most items a menu has.
const MOST: usize = NODE.len();

const _: () = assert!(
    GRAPH.len() <= MOST && LINK.len() <= MOST,
    "MOST holds every menu"
);

/// The context menu, kept between frames.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct ContextMenu {
    menu: MenuState,
    /// The link it opened on: the Link menu's.
    link: Option<LinkId>,
}

impl ContextMenu {
    /// Whether it is open.
    #[cfg(test)]
    pub(super) fn is_open(&self) -> bool {
        self.menu.is_open()
    }

    /// Where it lies, while it is open.
    #[cfg(test)]
    pub(super) fn rect(&self) -> Option<Rect> {
        self.menu.rect()
    }

    /// The item under the pointer or the keys, while it is open.
    #[cfg(test)]
    pub(super) fn highlighted(&self) -> Option<usize> {
        self.menu.highlighted()
    }

    /// Closes it: another document is shown.
    pub(super) fn stop(&mut self) {
        self.menu.close();
        self.link = None;
    }
}

/// The entries of the menu `context` opened, following the selection of `graph`, the graph the
/// editor shows: the nodes selected that it holds, the ids of those gone aside.
fn entries(context: &ContextMenu, (graph, selection): (&Graph, &Selection)) -> &'static [Entry] {
    let selected = selection.nodes().iter();
    if context.link.is_some() {
        &LINK
    } else if selected.copied().any(|node| graph.node(node).is_some()) {
        &NODE
    } else {
        &GRAPH
    }
}

/// Opens the menu of `view` where the pointer is in `rect` when its action triggers, while the
/// pointer is free and no drag of the editor runs. On a link beside the nodes, it is that
/// link's.
pub(super) fn open(ui: &Ui<'_>, view: &mut View, rect: Rect, style: &Style) {
    if !ui.triggered(&CONTEXT_MENU)
        || !ui.pointer_is_free()
        || view.selecting.is_dragging()
        || view.cutting.is_cutting()
    {
        return;
    }
    let Some(point) = ui.pointer().filter(|point| rect.contains(*point)) else {
        return;
    };
    view.context.link = link_at(view, rect, point, style);
    view.context.menu.open_at_pointer(point);
}

/// The link under `point` of the screen, beside the nodes: the topmost, drawn last.
fn link_at(view: &View, rect: Rect, point: Vec2, style: &Style) -> Option<LinkId> {
    let at = to_graph(view, rect, point);
    if view.shapes.covers(at) {
        return None;
    }
    #[allow(clippy::cast_possible_truncation, reason = "a zoom within its range")]
    let scale = view.camera.zoom as f32;
    // As near as the pointer finds a link to tell why it is invalid.
    let reach = style.link_width * 0.5 + style.socket_size / scale.max(f32::EPSILON);
    (view.shapes.wires().iter().rev())
        .find(|wire| links::is_near(&wire.curve, at, reach, scale))
        .map(|wire| wire.link)
}

/// Shows the menu of `view` while it is open, kept inside `window`, and carries out its choice
/// for the graph in `rect`, a node added as `owner`'s gesture. Returns the operation chosen,
/// which runs as its key's would.
pub(super) fn show(
    ui: &mut Ui<'_>,
    id: WidgetId,
    (view, rect, style): (&mut View, Rect, &Style),
    (session, owner, window): (&mut Session, Owner, Rect),
) -> Option<&'static str> {
    if !view.context.menu.is_open() {
        return None;
    }
    // The menu is this editor's: its operations act in the graph it shows, whatever another
    // editor under the pointer named meanwhile.
    if session.context().node_graph != view.path {
        session.context_mut().node_graph.clone_from(&view.path);
    }
    let shown = (view.graph(session.document()), view.selection(session));
    let entries = entries(&view.context, shown);
    let is_free = session.owner().is_none();
    let link = view.context.link;
    let is_linked = link.is_some_and(|link| shown.0.link_of(link).is_some());
    let adds = adding::Adds::of(view, session);
    let is_framed = view.shapes.bounds().is_some();
    let is_showing_unused = view.is_showing_unused;
    let menu = &mut view.context.menu;
    // The Add menu's sections, for the menu that holds them.
    let mut show_menu = |sections: &[MenuItem<'_>]| {
        let mut items = [MenuItem::Separator; MOST];
        for (item, entry) in items.iter_mut().zip(entries) {
            *item = match *entry {
                Entry::Title(title) => MenuItem::Title(tr(title)),
                Entry::Separator => MenuItem::Separator,
                Entry::Operation(action) => {
                    MenuItem::action(tr(action.label)).enabled(polls(action, session))
                }
                Entry::RemoveLink => {
                    MenuItem::action(tr(REMOVE_LINK)).enabled(is_free && is_linked)
                }
                Entry::FrameAll => MenuItem::action(tr(FRAME_ALL.label)).enabled(is_framed),
                Entry::ShowAll => MenuItem::action(tr(SHOW_ALL)).checked(is_showing_unused),
                Entry::Add => MenuItem::submenu(tr(ADD_ENTRY), sections),
            };
        }
        ui.menu(id, menu, &items[..entries.len()], window)
    };
    let lists = &mut view.adding.lists;
    let choice = if entries.contains(&Entry::Add) {
        let document = session.document();
        lists.refresh((document, view.generation), &view.path);
        lists.with_sections(document.graph(), adds, show_menu)
    } else {
        show_menu(&[])
    }?;
    let (&entry, path) = choice.path().split_first()?;
    match entries.get(entry).copied()? {
        Entry::Operation(action) => return Some(action.id),
        Entry::RemoveLink => {
            let removed = link.map(|link| {
                session.run(REMOVE_LINK, |document| {
                    ops::remove_links(document, &view.path, &[link])
                })
            });
            match removed {
                Some(Err(RunError::Busy(_))) => {
                    koebi_core::debug!("a link's removal waits for another editor's gesture");
                }
                Some(Err(error)) => koebi_core::warn!("the link could not be removed: {error:?}"),
                Some(Ok(_)) | None => {}
            }
        }
        Entry::FrameAll => {
            if let Some(camera) = framing(rect, &view.shapes) {
                let now = ui.input().time();
                view.navigation.move_to(view.camera, camera, now);
            }
        }
        Entry::ShowAll => view.is_showing_unused = !view.is_showing_unused,
        Entry::Add => {
            if let Some(chosen) = view.adding.lists.chosen(path, adds) {
                adding::add(ui, (view, rect, style), (session, owner), chosen);
            }
        }
        Entry::Title(_) | Entry::Separator => {}
    }
    // The graph, drawn before the menu, shows the change on the next frame.
    ui.request_redraw_after(core::time::Duration::ZERO);
    None
}

#[cfg(test)]
mod tests {
    use koebi_doc::{Selection, ops};

    use super::*;

    /// What the menu shows of `session`: its top graph and its selection.
    fn shown(session: &Session) -> (&Graph, &Selection) {
        (session.document().graph(), session.selection())
    }

    #[test]
    fn the_menu_follows_the_link_under_the_pointer_and_the_selection() {
        let (document, _) = ops::new_document().unwrap();
        let mut session = Session::new(document);
        let mut context = ContextMenu::default();
        assert_eq!(
            entries(&context, shown(&session))[0],
            Entry::Title(n_!("Node Graph"))
        );
        let output = session.document().graph().nodes().next().unwrap().id();
        let mut selection = Selection::default();
        selection.select_node(output);
        session
            .select(crate::operations::APPLICATION, selection)
            .unwrap();
        assert_eq!(
            entries(&context, shown(&session))[0],
            Entry::Title(n_!("Node"))
        );
        context.link = Some(LinkId(1));
        assert_eq!(
            entries(&context, shown(&session))[0],
            Entry::Title(n_!("Link"))
        );
        // No menu has two lines in a row, nor ends with one.
        for menu in [&NODE[..], &GRAPH[..], &LINK[..]] {
            assert!(menu.windows(2).all(|pair| pair != [Entry::Separator; 2]));
            assert_ne!(menu.last(), Some(&Entry::Separator));
            assert!(menu.len() <= MOST);
        }
    }
}

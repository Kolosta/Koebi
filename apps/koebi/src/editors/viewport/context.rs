//! The canvas's menus: its context menu (the right button), what it lists following the mode
//! and the selection; and the menus keys open ([`MENUS`]).
//!
//! - **Object mode, something selected:** the *Object* menu: *Add ▸*, *Select All*,
//!   *Deselect All*, *Invert Selection*, *Select Grouped ▸*, *Cut*, *Copy*, *Paste*,
//!   *Duplicate*, *Group*, *Ungroup*, *Parent ▸*, *Set Origin ▸*, *Convert ▸*, *Join*, *Delete*,
//!   *Selection to Cursor*, *Cursor to Selected*, *Define Preview ▸*. Shift+G opens *Select Grouped* on its own where the pointer is.
//! - **Object mode, nothing selected:** the *Viewport* menu: *Add ▸*, *Select All*, *Paste*,
//!   *Cursor to World Origin*, *Define Preview ▸*.
//! - **Edit mode:** the *Path* menu: *Select ▸*, *Show/Hide ▸*, *Handles ▸*, *Spline ▸*,
//!   *Toggle Cyclic*, *Merge ▸*, *Delete ▸*, *Selection to Cursor*, *Cursor to Selected*,
//!   *Define Preview ▸*. V, M and X open *Handles*, *Merge* and *Delete* on their own where the
//!   pointer is.
//! - **Line Mark mode:** the *Line Marks* menu: *Delete Marks*, *Cycle Side of Marks*, *Cycle
//!   Phase of Marks*, *Define Preview ▸*.
//!
//! What cannot run now is dimmed. Shift and the right button place the 2D cursor instead; what
//! lies over the canvas (the palette, the pages' names) has menus of its own.
//!
//! *Define Preview ▸ Whole Page* makes the first page the `.koebi` file's preview; *Zone…*
//! starts the zone tool ([`super::zone`]).

use koebi_core::Rect;
use koebi_doc::file::PreviewZone;
use koebi_doc::{Mode, Session};
use koebi_geom::Point;
use koebi_i18n::{n_, tr};
use koebi_input::ActionDef;
use koebi_ui::{MenuItem, MenuState, PointerButton, Ui, WidgetId};

use super::add;
use super::snap_pie::Snap;
use super::zone::ZoneTool;
use super::{Chosen, PLACE_CURSOR, Shown, Style, View, around};
use crate::operations::object::convert::CONVERT;
use crate::operations::object::copies::{COPY, CUT, DUPLICATE, PASTE};
use crate::operations::object::hierarchy::{GROUP, PARENT, UNGROUP};
use crate::operations::object::origin::SET_ORIGIN;
use crate::operations::object::{
    DELETE, DESELECT_ALL, JOIN, SELECT_ALL, SELECT_GROUPED, SELECT_INVERT,
};
use crate::operations::{MENUS, Menu, edit, line_mark, polls};
use crate::tools::Blocked;

/// An entry of the context menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entry {
    /// The menu's title (a message to translate).
    Title(&'static str),
    /// A line between groups.
    Separator,
    /// *Add ▸*: the Add menu.
    Add,
    /// The operation of an action.
    Operation(&'static ActionDef),
    /// A submenu of operations.
    Menu(&'static Menu),
    /// A move of the selection or of the 2D cursor.
    Snap(Snap),
    /// *Define Preview ▸ Whole Page / Zone…*.
    DefinePreview,
}

/// The Object menu: Object mode, something selected.
static OBJECT: [Entry; 26] = [
    Entry::Title(n_!("Object")),
    Entry::Add,
    Entry::Separator,
    Entry::Operation(&SELECT_ALL),
    Entry::Operation(&DESELECT_ALL),
    Entry::Operation(&SELECT_INVERT),
    Entry::Menu(&SELECT_GROUPED),
    Entry::Separator,
    Entry::Operation(&CUT),
    Entry::Operation(&COPY),
    Entry::Operation(&PASTE),
    Entry::Operation(&DUPLICATE),
    Entry::Separator,
    Entry::Operation(&GROUP),
    Entry::Operation(&UNGROUP),
    Entry::Menu(&PARENT),
    Entry::Menu(&SET_ORIGIN),
    Entry::Menu(&CONVERT),
    Entry::Separator,
    Entry::Operation(&JOIN),
    Entry::Operation(&DELETE),
    Entry::Separator,
    Entry::Snap(Snap::SelectionToCursor),
    Entry::Snap(Snap::CursorToSelected),
    Entry::Separator,
    Entry::DefinePreview,
];

/// The Viewport menu: Object mode, nothing selected.
static VIEWPORT: [Entry; 10] = [
    Entry::Title(n_!("Viewport")),
    Entry::Add,
    Entry::Separator,
    Entry::Operation(&SELECT_ALL),
    Entry::Separator,
    Entry::Operation(&PASTE),
    Entry::Separator,
    Entry::Snap(Snap::CursorToWorldOrigin),
    Entry::Separator,
    Entry::DefinePreview,
];

/// The Path menu: Edit mode.
static PATH: [Entry; 15] = [
    Entry::Title(n_!("Path")),
    Entry::Menu(&edit::select::SELECT),
    Entry::Menu(&edit::select::SHOW_HIDE),
    Entry::Separator,
    Entry::Menu(&edit::HANDLES),
    Entry::Menu(&edit::SPLINE),
    Entry::Operation(&edit::TOGGLE_CYCLIC),
    Entry::Separator,
    Entry::Menu(&edit::MERGE),
    Entry::Menu(&edit::DELETE),
    Entry::Separator,
    Entry::Snap(Snap::SelectionToCursor),
    Entry::Snap(Snap::CursorToSelected),
    Entry::Separator,
    Entry::DefinePreview,
];

/// The menu of Line Mark mode.
static LINE_MARKS: [Entry; 6] = [
    Entry::Title(n_!("Line Marks")),
    Entry::Operation(&line_mark::DELETE),
    Entry::Operation(&line_mark::CYCLE_SIDE),
    Entry::Operation(&line_mark::CYCLE_PHASE),
    Entry::Separator,
    Entry::DefinePreview,
];

/// The most items a menu has.
const MOST: usize = if OBJECT.len() > PATH.len() {
    OBJECT.len()
} else {
    PATH.len()
};

/// The most submenus of operations a menu has.
const MOST_MENUS: usize = 6;

/// The most items a menu of operations has.
const MOST_ITEMS: usize = 8;

/// The entries of the context menu for `session`'s mode and selection.
fn entries(session: &Session) -> &'static [Entry] {
    match session.mode() {
        Mode::Object if session.selection().objects().is_empty() => &VIEWPORT,
        Mode::Object => &OBJECT,
        Mode::Edit => &PATH,
        Mode::LineMark => &LINE_MARKS,
    }
}

/// The items of `menu` into `out`, each dimmed when its operation cannot run on `session`;
/// how many.
fn operations_into(menu: &Menu, session: &Session, out: &mut [MenuItem<'_>]) -> usize {
    for (item, entry) in out.iter_mut().zip(menu.items) {
        *item = entry.map_or(MenuItem::Separator, |action| {
            MenuItem::action(tr(action.label)).enabled(polls(action, session))
        });
    }
    menu.items.len().min(out.len())
}

/// The *Define Preview* submenu's items.
const WHOLE_PAGE: usize = 0;
/// *Zone…*.
const ZONE: usize = 1;

/// The canvas's menus, kept between frames: one is open at a time.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ContextMenu {
    menu: MenuState,
    /// The menu of [`MENUS`] a key opened, while it is open; else the context menu.
    keyed: Option<usize>,
}

impl ContextMenu {
    /// Whether it is open.
    #[cfg(test)]
    pub(crate) fn is_open(&self) -> bool {
        self.menu.is_open()
    }

    /// The item under the pointer or the keys, while it is open.
    #[cfg(test)]
    pub(crate) fn highlighted(&self) -> Option<usize> {
        self.menu.highlighted()
    }
}

impl ContextMenu {
    /// Opens the menu on a secondary press over `area` away from what lies over it
    /// (`blocked`), unless the zone tool runs. Shift and the right button place the 2D cursor
    /// instead.
    pub(super) fn open(&mut self, ui: &Ui<'_>, area: Rect, blocked: Blocked<'_>, zone: &ZoneTool) {
        if !zone.is_editing()
            && ui.pointer_is_free()
            && !ui.triggered(&PLACE_CURSOR)
            && let Some(point) = ui
                .button_press_position(PointerButton::Secondary)
                .filter(|point| area.contains(*point) && !blocked.contains(*point))
        {
            self.keyed = None;
            self.menu.open_at_pointer(point);
        }
    }

    /// Opens the menu whose key is pressed in the mode (Shift+G, V, M, X) where the pointer is,
    /// over `area` away from what lies over it (`blocked`).
    pub(super) fn open_keyed(&mut self, ui: &Ui<'_>, area: Rect, blocked: Blocked<'_>) {
        let Some(index) = MENUS.iter().position(|(action, _)| ui.triggered(action)) else {
            return;
        };
        if let Some(pointer) = ui
            .pointer()
            .filter(|point| area.contains(*point) && !blocked.contains(*point))
        {
            self.keyed = Some(index);
            self.menu.open_at_pointer(pointer);
        }
    }
}

/// Shows the context menu while it is open, kept inside the window, and carries out its
/// choice. Returns what the window carries out: an operation chosen, which runs as its key's
/// would, saying what it tells; the preview zone chosen, the whole page at once (a zone goes
/// through `zone`'s tool).
pub(super) fn show(
    ui: &mut Ui<'_>,
    id: WidgetId,
    view: &mut View,
    zone: &mut ZoneTool,
    style: &Style,
    shown: &mut Shown<'_>,
) -> Option<Chosen> {
    if !view.context.menu.is_open() {
        return None;
    }
    let session = &*shown.session;
    let keyed = view.context.keyed.map(|index| MENUS[index].1);
    let entries = if keyed.is_some() {
        &[][..]
    } else {
        entries(session)
    };
    let adding = add::AddMenu::offered(shown.capabilities);
    let mut add_items = [MenuItem::Separator; add::ITEMS];
    let add_items = adding.items(&mut add_items);
    let define = [
        MenuItem::action(tr("Whole Page")),
        MenuItem::action(tr("Zone\u{2026}")).enabled(shown.page.is_some()),
    ];
    let free = session.owner().is_none();
    // The submenus of operations, before the items holding them.
    let mut submenus = [[MenuItem::Separator; MOST_ITEMS]; MOST_MENUS];
    let mut sizes = [0; MOST_MENUS];
    let menus = entries.iter().filter_map(|entry| match *entry {
        Entry::Menu(menu) => Some(menu),
        _ => None,
    });
    for ((items, size), menu) in submenus.iter_mut().zip(&mut sizes).zip(menus) {
        *size = operations_into(menu, session, items);
    }
    let mut items = [MenuItem::Separator; MOST];
    let count = if let Some(menu) = keyed {
        items[0] = MenuItem::Title(tr(menu.title));
        1 + operations_into(menu, session, &mut items[1..])
    } else {
        let mut submenu = 0;
        for (item, entry) in items.iter_mut().zip(entries) {
            *item = match *entry {
                Entry::Title(title) => MenuItem::Title(tr(title)),
                Entry::Separator => MenuItem::Separator,
                // Dimmed when the document's module adds nothing.
                Entry::Add => {
                    MenuItem::submenu(tr("Add"), add_items).enabled(free && !adding.is_empty())
                }
                Entry::Operation(action) => {
                    MenuItem::action(tr(action.label)).enabled(polls(action, session))
                }
                Entry::Menu(menu) => {
                    let items = &submenus[submenu][..sizes[submenu]];
                    submenu += 1;
                    MenuItem::submenu(tr(menu.title), items)
                }
                Entry::Snap(snap) => {
                    MenuItem::action(tr(snap.action().label)).enabled(snap.poll(session))
                }
                Entry::DefinePreview => MenuItem::submenu(tr("Define Preview"), &define),
            };
        }
        entries.len()
    };
    let choice = ui.menu(
        id.with(300),
        &mut view.context.menu,
        &items[..count],
        shown.window,
    )?;
    let path = choice.path();
    if let Some(menu) = keyed {
        // Below the title.
        let chosen = path[0]
            .checked_sub(1)
            .and_then(|index| menu.items.get(index));
        return match chosen {
            Some(Some(action)) => Some(Chosen::Operation(action.id)),
            _ => None,
        };
    }
    match (entries.get(path[0]).copied(), path.get(1).copied()) {
        (Some(Entry::Add), Some(index)) => {
            if let Some(chosen) = adding.chosen(index) {
                let middle = shown.page.map_or(Point::ORIGIN, koebi_geom::Rect::center);
                add::pick(shown.session, chosen, middle);
            }
            None
        }
        (Some(Entry::Operation(action)), None) => Some(Chosen::Operation(action.id)),
        (Some(Entry::Menu(menu)), Some(index)) => match menu.items.get(index) {
            Some(Some(action)) => Some(Chosen::Operation(action.id)),
            _ => None,
        },
        (Some(Entry::Snap(snap)), None) => {
            let around = around(view, style, shown);
            snap.run(shown.session, around);
            None
        }
        (Some(Entry::DefinePreview), Some(WHOLE_PAGE)) => {
            Some(Chosen::Zone(PreviewZone::FirstPage))
        }
        (Some(Entry::DefinePreview), Some(ZONE)) => {
            if let Some(page) = shown.page {
                zone.start_on(shown.zone, page);
            }
            None
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use koebi_doc::{Selection, ops};

    use super::*;

    #[test]
    fn the_menu_follows_the_mode_and_the_selection() {
        let (mut document, page) = ops::new_document().unwrap();
        let square = ops::add_shape(
            &mut document,
            page.stack,
            ops::Shape::Rectangle(koebi_geom::Vector::new(4.0, 4.0)),
        )
        .unwrap();
        let mut session = Session::new(document);
        assert_eq!(entries(&session)[0], Entry::Title(n_!("Viewport")));
        let mut selection = Selection::default();
        selection.select(square);
        session
            .select(crate::operations::APPLICATION, selection)
            .unwrap();
        assert_eq!(entries(&session)[0], Entry::Title(n_!("Object")));
        session.set_mode(Mode::Edit).unwrap();
        assert_eq!(entries(&session)[0], Entry::Title(n_!("Path")));
        session.set_mode(Mode::LineMark).unwrap();
        assert_eq!(entries(&session)[0], Entry::Title(n_!("Line Marks")));
        // Every menu ends with Define Preview, and no group is empty.
        for menu in [&OBJECT[..], &VIEWPORT[..], &PATH[..], &LINE_MARKS[..]] {
            assert_eq!(menu.last(), Some(&Entry::DefinePreview));
            assert!(menu.windows(2).all(|pair| pair != [Entry::Separator; 2]));
        }
    }

    #[test]
    fn the_menus_of_operations_fit_what_is_kept_for_them() {
        for entries in [&OBJECT[..], &VIEWPORT[..], &PATH[..], &LINE_MARKS[..]] {
            let menus = entries.iter().filter_map(|entry| match entry {
                Entry::Menu(menu) => Some(menu),
                _ => None,
            });
            let mut count = 0;
            for menu in menus {
                assert!(menu.items.len() <= MOST_ITEMS);
                count += 1;
            }
            assert!(count <= MOST_MENUS);
        }
        // A menu a key opens holds its title too.
        for (_, menu) in &MENUS {
            assert!(menu.items.len() < MOST);
            assert!(menu.items.len() <= MOST_ITEMS);
        }
    }
}

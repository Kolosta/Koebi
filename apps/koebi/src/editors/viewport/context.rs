//! The canvas's context menu (the right button), as Blender's: what it lists follows the mode
//! and the selection.
//!
//! - **Object mode, something selected:** the *Object* menu: *Add ▸*, *Select All*,
//!   *Deselect All*, *Delete*, *Selection to Cursor*, *Cursor to Selected*, *Define Preview ▸*.
//! - **Object mode, nothing selected:** the *Viewport* menu: *Add ▸*, *Select All*, *Cursor to
//!   World Origin*, *Define Preview ▸*.
//! - **Edit and Line Mark modes:** *Define Preview ▸*, until their own menus come with them.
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
use super::{PLACE_CURSOR, Shown, Style, View, around};
use crate::operations::{self, DELETE, DESELECT_ALL, SELECT_ALL};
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
    /// A move of the selection or of the 2D cursor.
    Snap(Snap),
    /// *Define Preview ▸ Whole Page / Zone…*.
    DefinePreview,
}

/// The Object menu: Object mode, something selected.
static OBJECT: [Entry; 11] = [
    Entry::Title(n_!("Object")),
    Entry::Add,
    Entry::Separator,
    Entry::Operation(&SELECT_ALL),
    Entry::Operation(&DESELECT_ALL),
    Entry::Operation(&DELETE),
    Entry::Separator,
    Entry::Snap(Snap::SelectionToCursor),
    Entry::Snap(Snap::CursorToSelected),
    Entry::Separator,
    Entry::DefinePreview,
];

/// The Viewport menu: Object mode, nothing selected.
static VIEWPORT: [Entry; 8] = [
    Entry::Title(n_!("Viewport")),
    Entry::Add,
    Entry::Separator,
    Entry::Operation(&SELECT_ALL),
    Entry::Separator,
    Entry::Snap(Snap::CursorToWorldOrigin),
    Entry::Separator,
    Entry::DefinePreview,
];

/// The menu of the other modes.
static OTHER: [Entry; 1] = [Entry::DefinePreview];

/// The most entries a context menu has.
const MOST: usize = OBJECT.len();

/// The entries of the context menu for `session`'s mode and selection.
fn entries(session: &Session) -> &'static [Entry] {
    match session.mode() {
        Mode::Object if session.selection().objects().is_empty() => &VIEWPORT,
        Mode::Object => &OBJECT,
        Mode::Edit | Mode::LineMark => &OTHER,
    }
}

/// The *Define Preview* submenu's items.
const WHOLE_PAGE: usize = 0;
/// *Zone…*.
const ZONE: usize = 1;

/// The canvas's context menu, kept between frames.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ContextMenu {
    menu: MenuState,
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
            self.menu.open_at_pointer(point);
        }
    }
}

/// Shows the context menu while it is open, kept inside the window, and runs its choice.
/// Returns the preview zone chosen: the whole page at once; a zone through `zone`'s tool, once
/// it keeps one.
pub(super) fn show(
    ui: &mut Ui<'_>,
    id: WidgetId,
    view: &mut View,
    zone: &mut ZoneTool,
    style: &Style,
    shown: &mut Shown<'_>,
) -> Option<PreviewZone> {
    if !view.context.menu.is_open() {
        return None;
    }
    let session = &*shown.session;
    let entries = entries(session);
    let adding = add::items();
    let define = [
        MenuItem::action(tr("Whole Page")),
        MenuItem::action(tr("Zone\u{2026}")).enabled(shown.page.is_some()),
    ];
    let free = session.owner().is_none();
    let mut items = [MenuItem::Separator; MOST];
    for (item, entry) in items.iter_mut().zip(entries) {
        *item = match *entry {
            Entry::Title(title) => MenuItem::Title(tr(title)),
            Entry::Separator => MenuItem::Separator,
            Entry::Add => MenuItem::submenu(tr("Add"), &adding).enabled(free),
            Entry::Operation(action) => MenuItem::action(tr(action.label)).enabled(
                operations::find(action.id).is_some_and(|operation| operation.poll(session)),
            ),
            Entry::Snap(snap) => {
                MenuItem::action(tr(snap.action().label)).enabled(snap.poll(session))
            }
            Entry::DefinePreview => MenuItem::submenu(tr("Define Preview"), &define),
        };
    }
    let count = entries.len();
    let choice = ui.menu(
        id.with(300),
        &mut view.context.menu,
        &items[..count],
        shown.window,
    )?;
    let path = choice.path();
    match (entries.get(path[0]).copied(), path.get(1).copied()) {
        (Some(Entry::Add), Some(index)) => {
            if let Some(added) = add::chosen(index) {
                let middle = shown.page.map_or(Point::ORIGIN, koebi_geom::Rect::center);
                if let Err(error) = add::add(shown.session, added, middle) {
                    koebi_core::warn!("the Add menu could not add {added:?}: {error:?}");
                }
            }
            None
        }
        (Some(Entry::Operation(action)), None) => {
            operations::run(action.id, shown.session);
            None
        }
        (Some(Entry::Snap(snap)), None) => {
            let around = around(view, style, shown);
            snap.run(shown.session, around);
            None
        }
        (Some(Entry::DefinePreview), Some(WHOLE_PAGE)) => Some(PreviewZone::FirstPage),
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
        session.select(operations::APPLICATION, selection).unwrap();
        assert_eq!(entries(&session)[0], Entry::Title(n_!("Object")));
        session.set_mode(Mode::Edit).unwrap();
        assert_eq!(entries(&session), [Entry::DefinePreview]);
        // Every menu ends with Define Preview, and no group is empty.
        for menu in [&OBJECT[..], &VIEWPORT[..], &OTHER[..]] {
            assert_eq!(menu.last(), Some(&Entry::DefinePreview));
            assert!(menu.windows(2).all(|pair| pair != [Entry::Separator; 2]));
        }
    }
}

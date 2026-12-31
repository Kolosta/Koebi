//! [`MenuItem`]: the entries of a menu (actions, submenus, separators, titles) and their
//! builders.

use koebi_input::Shortcut;

use super::state::MAX_DEPTH;
use koebi_core::Color;
use koebi_icons::IconId;

/// The option an action sets, and how its row shows it. Choosing such an item leaves the menu
/// open: several can be set in one opening.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MenuMark {
    /// None: choosing the item closes the menu.
    #[default]
    None,
    /// The box of a checkbox, checked while on: an option that is set or not.
    Check(bool),
    /// The colors of the current choice while on, and nothing before the label: one choice among
    /// the radio items next to it.
    Radio(bool),
}

/// A choice of a menu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuAction<'a> {
    /// What it does.
    pub label: &'a str,
    /// An icon before the label.
    pub icon: Option<IconId>,
    /// The icon's own color while enabled (a color tag's), instead of the menu's.
    pub tint: Option<Color>,
    /// How many steps its icon and label lie in from the others' (a level of a tree): a step
    /// is an icon's room.
    pub indent: u8,
    /// Its shortcut, shown at the end.
    pub shortcut: Option<&'a str>,
    /// A shortcut shown as key caps at the end, instead of text: the key a choice stands for.
    pub caps: Option<Shortcut>,
    /// The option it sets, if it sets one.
    pub mark: MenuMark,
    /// Disabled items show but cannot be chosen.
    pub enabled: bool,
    /// The current choice of a dropdown.
    pub selected: bool,
    /// What it does at more length, shown in a tooltip while the pointer rests on it.
    pub tooltip: Option<&'a str>,
}

/// An item opening a submenu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Submenu<'a> {
    /// What the submenu holds.
    pub label: &'a str,
    /// An icon before the label.
    pub icon: Option<IconId>,
    /// The items of the submenu.
    pub items: &'a [MenuItem<'a>],
    /// A disabled submenu shows but does not open.
    pub enabled: bool,
}

/// An entry of a menu.
///
/// Menus nest eight levels deep at most: the root and seven levels of submenus; a submenu of
/// the eighth level shows disabled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MenuItem<'a> {
    /// A choice.
    Action(MenuAction<'a>),
    /// An item opening a submenu.
    Submenu(Submenu<'a>),
    /// A line between groups of items.
    Separator,
    /// A heading above a group of items.
    Title(&'a str),
}

impl<'a> MenuItem<'a> {
    /// An enabled choice.
    pub const fn action(label: &'a str) -> Self {
        Self::Action(MenuAction {
            label,
            icon: None,
            tint: None,
            indent: 0,
            shortcut: None,
            caps: None,
            mark: MenuMark::None,
            enabled: true,
            selected: false,
            tooltip: None,
        })
    }

    /// An enabled item opening a submenu of `items` (see the depth limit on [`MenuItem`]).
    pub const fn submenu(label: &'a str, items: &'a [MenuItem<'a>]) -> Self {
        Self::Submenu(Submenu {
            label,
            icon: None,
            items,
            enabled: true,
        })
    }

    /// The same choice or submenu, showing `icon` before its label.
    #[must_use]
    pub const fn icon(self, icon: IconId) -> Self {
        match self {
            Self::Action(mut action) => {
                action.icon = Some(icon);
                Self::Action(action)
            }
            Self::Submenu(mut submenu) => {
                submenu.icon = Some(icon);
                Self::Submenu(submenu)
            }
            other => other,
        }
    }

    /// The same choice, showing `shortcut`.
    #[must_use]
    pub const fn shortcut(self, shortcut: &'a str) -> Self {
        match self {
            Self::Action(mut action) => {
                action.shortcut = Some(shortcut);
                Self::Action(action)
            }
            other => other,
        }
    }

    /// The same choice, showing `shortcut` as key caps at its end ([`crate::Ui::key_caps`]):
    /// the key or button a choice stands for.
    #[must_use]
    pub const fn caps(self, shortcut: Shortcut) -> Self {
        match self {
            Self::Action(mut action) => {
                action.caps = Some(shortcut);
                Self::Action(action)
            }
            other => other,
        }
    }

    /// The same choice, explained by `tooltip` while the pointer rests on it.
    #[must_use]
    pub const fn tooltip(self, tooltip: &'a str) -> Self {
        match self {
            Self::Action(mut action) => {
                action.tooltip = Some(tooltip);
                Self::Action(action)
            }
            other => other,
        }
    }

    /// The same choice or submenu, enabled or not.
    #[must_use]
    pub const fn enabled(self, enabled: bool) -> Self {
        match self {
            Self::Action(mut action) => {
                action.enabled = enabled;
                Self::Action(action)
            }
            Self::Submenu(mut submenu) => {
                submenu.enabled = enabled;
                Self::Submenu(submenu)
            }
            other => other,
        }
    }

    /// The same choice, its icon drawn in `color` while it is enabled (a swatch of what it
    /// sets): the icon is [`MenuItem::icon`]'s.
    #[must_use]
    pub const fn tinted(self, color: Color) -> Self {
        match self {
            Self::Action(mut action) => {
                action.tint = Some(color);
                Self::Action(action)
            }
            other => other,
        }
    }

    /// The same choice, its icon and label `steps` icons' room in from the others': a level
    /// of a tree listed flat.
    #[must_use]
    pub const fn indented(self, steps: u8) -> Self {
        match self {
            Self::Action(mut action) => {
                action.indent = steps;
                Self::Action(action)
            }
            other => other,
        }
    }

    /// The same choice, marked as the current one or not.
    #[must_use]
    pub const fn selected(self, selected: bool) -> Self {
        match self {
            Self::Action(mut action) => {
                action.selected = selected;
                Self::Action(action)
            }
            other => other,
        }
    }

    /// The same choice as an option, `checked` or not: a checkbox and its label over the whole
    /// row. Choosing it leaves the menu open: change what `checked` tells.
    #[must_use]
    pub const fn checked(self, checked: bool) -> Self {
        self.mark(MenuMark::Check(checked))
    }

    /// The same choice as one of several, `on` for the current one, which shows in the colors of
    /// [`MenuItem::selected`]. Choosing it leaves the menu open, unlike a dropdown's choices.
    #[must_use]
    pub const fn radio(self, on: bool) -> Self {
        self.mark(MenuMark::Radio(on))
    }

    pub(super) const fn mark(self, mark: MenuMark) -> Self {
        match self {
            Self::Action(mut action) => {
                action.mark = mark;
                Self::Action(action)
            }
            other => other,
        }
    }

    /// `true` for items of `level` that can be highlighted: enabled choices, and enabled
    /// submenus above the deepest level.
    pub(crate) fn is_active_at(&self, level: usize) -> bool {
        match self {
            Self::Action(action) => action.enabled,
            Self::Submenu(submenu) => submenu.enabled && level + 1 < MAX_DEPTH,
            Self::Separator | Self::Title(_) => false,
        }
    }

    /// `true` for the current choice: a dropdown's, or one of several.
    pub(super) fn is_current(&self) -> bool {
        matches!(self, Self::Action(action)
            if action.selected || action.mark == MenuMark::Radio(true))
    }

    /// `true` for the items that set an option, which leaves the menu open.
    pub(super) fn is_marked(&self) -> bool {
        matches!(self, Self::Action(action) if action.mark != MenuMark::None)
    }

    /// The items of the submenu this item of `level` opens, if it opens one.
    pub(crate) fn opens(&self, level: usize) -> Option<&'a [MenuItem<'a>]> {
        match self {
            Self::Submenu(submenu) if self.is_active_at(level) => Some(submenu.items),
            _ => None,
        }
    }
}

/// The items of a menu kept from frame to frame, whatever their labels borrow: a menu of names
/// known only at run time (font families, files) fills this list each frame, in storage kept
/// from the frames before, instead of collecting a new one (CLAUDE.md, *Hot paths*). Once the
/// list stops growing, a frame costs no allocation.
#[derive(Clone, Debug, Default)]
pub struct MenuItems {
    /// Empty between frames: only its allocation is kept.
    storage: Vec<MenuItem<'static>>,
}

impl MenuItems {
    /// An empty list, allocating nothing until it is filled.
    pub const fn new() -> Self {
        Self {
            storage: Vec::new(),
        }
    }

    /// Calls `show` with `items` in a slice, held in the kept storage; empties it afterwards.
    pub fn with<'a, R>(
        &mut self,
        items: impl IntoIterator<Item = MenuItem<'a>>,
        show: impl FnOnce(&[MenuItem<'a>]) -> R,
    ) -> R {
        let mut list = recycle(core::mem::take(&mut self.storage));
        list.extend(items);
        let result = show(&list);
        self.storage = recycle(list);
        result
    }
}

/// An empty list of items borrowing for another lifetime, in the same storage: the items of
/// both have the same layout, so collecting the emptied list's iterator reuses its allocation
/// (`Vec`'s in-place collection; the tests check that nothing is allocated).
#[allow(
    clippy::unnecessary_filter_map,
    reason = "the items change lifetime: `filter` would keep the old one"
)]
fn recycle<'b>(mut list: Vec<MenuItem<'_>>) -> Vec<MenuItem<'b>> {
    list.clear();
    list.into_iter().filter_map(|_| None).collect()
}

//! [`MenuState`]: whether a menu is open, where it opens, its open submenus, their highlighted
//! items and the timers of the pointer; [`MenuChoice`]: the item chosen.

use core::time::Duration;

use koebi_core::{Rect, Space, Vec2};

use super::MenuItem;
use super::search::Search;
use crate::widgets::parts::{Placed, Placement};

/// The deepest a menu nests: the root and seven levels of submenus.
pub(super) const MAX_DEPTH: usize = 8;

/// What a menu opens from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Anchor {
    /// A point: its top-left corner there, or wherever it fits around it.
    Point(Vec2),
    /// The pointer: over its last choice, or its first item, as far as it fits. Its first frame
    /// turns it into an `Origin`.
    Pointer(Vec2),
    /// Its top-left corner there, as far as it fits.
    Origin(Vec2),
    /// A control, beside which it opens as the placement says.
    Control(Rect, Placement),
}

impl Anchor {
    /// The anchor, given in the local units of `space`, in the window's logical pixels.
    pub(super) fn in_window(self, space: Space) -> Self {
        match self {
            Self::Point(point) => Self::Point(space.map_point(point)),
            Self::Pointer(point) => Self::Pointer(space.map_point(point)),
            Self::Origin(point) => Self::Origin(space.map_point(point)),
            Self::Control(rect, placement) => Self::Control(space.map_rect(rect), placement),
        }
    }
}

/// One open level: the root menu or a submenu.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Level {
    /// The item of the parent level this submenu opened from (unused for the root).
    pub(super) parent: usize,
    /// The highlighted item.
    pub(super) highlighted: Option<usize>,
    /// How far its items are scrolled.
    pub(super) scroll: f32,
    /// Where it was drawn on the last frame.
    pub(super) rect: Rect,
}

/// The item the pointer rests on, and since when.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Rest {
    pub(super) level: usize,
    pub(super) item: usize,
    pub(super) since: Duration,
}

/// Where the pointer was last seen over the item, listed by `level`, of an open submenu: while
/// it heads from there towards the submenu, the items it crosses do not take over.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Aim {
    pub(super) level: usize,
    pub(super) origin: Vec2,
    /// When it left the item, and when it last moved since.
    pub(super) left: Option<(Duration, Duration)>,
}

/// Whether a menu is open, where, its open submenus and their highlighted items. Keep one per
/// menu, between frames.
///
/// What it is opened at, and what it tells of where it lies, is in the local units of the space
/// the menu is shown from ([`Ui::space`](crate::Ui::space)): the menu itself draws at the
/// window's scale, beside them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuState {
    /// What it opens from, in the local units of `space`.
    pub(super) anchor: Option<Anchor>,
    /// The space the menu was last shown from: its anchor's, mapping it to the window.
    pub(super) space: Space,
    /// Open levels: the root, then its open submenus.
    pub(super) depth: usize,
    pub(super) levels: [Level; MAX_DEPTH],
    pub(super) rest: Option<Rest>,
    pub(super) aim: Option<Aim>,
    /// The item under the pointer when the pointer last took the highlight.
    pub(super) pointed: Option<(usize, usize)>,
    /// Where the pointer was on the last frame: it takes the highlight over from the
    /// keyboard only when it moves.
    pub(super) pointer: Option<Vec2>,
    /// The aim held an item back: it takes over once the grace ends, moved or not.
    pub(super) waiting: bool,
    /// Where the press that opened the menu or its last submenu began, in the window's logical
    /// pixels, until its release: moved over an item meanwhile, the release chooses it.
    pub(super) held: Option<Vec2>,
    /// Where the root opened on the last frame, in the window's logical pixels, like the
    /// levels' rectangles.
    pub(super) placed: Option<Placed>,
    /// Whether the pointer came near the menus since they opened: only then does moving away
    /// close them (a menu opened far from the pointer waits for it).
    pub(super) armed: bool,
    /// The item of the root last chosen, kept while the menu is closed.
    pub(super) last_choice: Option<usize>,
    /// The text of its search field, when it searches ([`Ui::search_menu`](crate::Ui::search_menu)).
    pub(super) search: Search,
}

impl MenuState {
    /// A closed menu.
    pub const fn new() -> Self {
        Self {
            anchor: None,
            space: Space::IDENTITY,
            depth: 0,
            levels: [Level {
                parent: 0,
                highlighted: None,
                scroll: 0.0,
                rect: Rect::ZERO,
            }; MAX_DEPTH],
            rest: None,
            aim: None,
            pointed: None,
            pointer: None,
            waiting: false,
            held: None,
            placed: None,
            armed: false,
            last_choice: None,
            search: Search::new(),
        }
    }

    /// Opens the menu with its top-left corner at `point`, or wherever it fits around it.
    pub fn open_at(&mut self, point: Vec2) {
        self.open(Anchor::Point(point));
    }

    /// Opens the menu around `pointer`, so that the pointer lies over the item last chosen, or
    /// over its first item if none was: a context menu. The pointer lies towards the end of the
    /// item (`menu.open.pointer-share`). A menu that would leave its bounds stays inside them,
    /// the pointer then lying elsewhere over it, or beside it.
    pub fn open_at_pointer(&mut self, pointer: Vec2) {
        self.open(Anchor::Pointer(pointer));
    }

    /// Opens the menu beside `control`, as `placement` says.
    pub fn open_for(&mut self, control: Rect, placement: Placement) {
        self.open(Anchor::Control(control, placement));
    }

    /// Opens the menu below `control`, at least as wide: a dropdown.
    pub fn open_below(&mut self, control: Rect) {
        self.open_for(control, Placement::BELOW);
    }

    fn open(&mut self, anchor: Anchor) {
        self.close();
        self.anchor = Some(anchor);
        self.depth = 1;
    }

    /// Moves the control an open menu belongs to: the menu follows a layout that changes.
    pub fn follow(&mut self, control: Rect) {
        if let Some(Anchor::Control(rect, _)) = &mut self.anchor {
            *rect = control;
        }
    }

    /// Closes the menu and its submenus. It remembers its last choice, and forgets what its
    /// search field holds.
    pub fn close(&mut self) {
        let last_choice = self.last_choice;
        let mut search = core::mem::take(&mut self.search);
        search.clear();
        *self = Self::new();
        self.last_choice = last_choice;
        self.search = search;
    }

    /// Closes the menu after `choice`, and remembers it.
    pub(super) fn close_with(&mut self, choice: &MenuChoice) {
        self.remember(choice);
        self.close();
    }

    /// Remembers `choice`: not one among what a search found, whose rows are not the root's.
    pub(super) fn remember(&mut self, choice: &MenuChoice) {
        if self.search.text.is_empty() {
            self.last_choice = Some(choice.path()[0]);
        }
    }

    /// `true` when the menu of `items` stays open after `choice`: it sets an option.
    pub(super) fn stays_after(&self, items: &[MenuItem<'_>], choice: &MenuChoice) -> bool {
        self.items_at(items, choice.path().len() - 1)
            .and_then(|items| items.get(choice.index()))
            .is_some_and(MenuItem::is_marked)
    }

    /// The item of `items`, the root's, a menu opened at the pointer opens over: the last
    /// choice if it can still be chosen, else the first item that can.
    pub(super) fn item_under_pointer(&self, items: &[MenuItem<'_>]) -> usize {
        self.last_choice
            .filter(|last| items.get(*last).is_some_and(|item| item.is_active_at(0)))
            .or_else(|| items.iter().position(|item| item.is_active_at(0)))
            .unwrap_or(0)
    }

    /// `true` while the menu is open.
    pub fn is_open(&self) -> bool {
        self.anchor.is_some() && self.depth > 0
    }

    /// How many menus are open: the root and its open submenus.
    pub fn depth(&self) -> usize {
        if self.is_open() { self.depth } else { 0 }
    }

    /// The highlighted item of the innermost open menu, by index.
    pub fn highlighted(&self) -> Option<usize> {
        self.depth
            .checked_sub(1)
            .and_then(|level| self.levels[level].highlighted)
    }

    /// Where the root menu opened on the last frame, beside its control: what the control
    /// reads to square the corners where the menu meets it.
    pub fn placed(&self) -> Option<Placed> {
        self.placed.filter(|_| self.is_open()).map(|placed| Placed {
            rect: self.space.unmap_rect(placed.rect),
            ..placed
        })
    }

    /// Where the root menu lay on the last frame, while open: what lies under the pointer
    /// there belongs to the menu.
    pub fn rect(&self) -> Option<Rect> {
        let rect = self.levels[0].rect;
        (self.is_open() && !rect.is_empty()).then(|| self.space.unmap_rect(rect))
    }

    /// The control the menu opens beside and its placement, while open.
    pub(crate) fn opened_for(&self) -> Option<(Rect, Placement)> {
        match self.anchor {
            Some(Anchor::Control(rect, placement)) if self.is_open() => Some((rect, placement)),
            _ => None,
        }
    }

    /// The control the menu belongs to, if it opened beside one, in the window's logical
    /// pixels.
    pub(super) fn control(&self) -> Option<Rect> {
        self.opened_for().map(|(rect, _)| self.space.map_rect(rect))
    }

    /// Keeps the open levels `0..=level` and closes the deeper ones.
    pub(super) fn close_below(&mut self, level: usize) {
        self.depth = self.depth.min(level + 1);
        self.aim = None;
        self.waiting = false;
    }

    /// The pointer, at `pointer`, lies over the item of `level` whose submenu is open: what it
    /// heads for from now on is measured from here.
    pub(super) fn aim_from(&mut self, level: usize, pointer: Option<Vec2>) {
        self.aim = pointer.map(|origin| Aim {
            level,
            origin,
            left: None,
        });
    }

    /// Opens the submenu of `item` of `level` (closing what was open deeper); `false` past
    /// the deepest level, where nothing opens.
    pub(super) fn open_submenu(&mut self, level: usize, item: usize) -> bool {
        if level + 1 >= MAX_DEPTH {
            return false;
        }
        self.depth = level + 2;
        self.levels[level].highlighted = Some(item);
        self.levels[level + 1] = Level {
            parent: item,
            ..Level::default()
        };
        self.aim = None;
        self.waiting = false;
        true
    }

    /// The items of `level`, following the open submenus from `root`; `None` when the items
    /// changed under an open submenu.
    pub(super) fn items_at<'a>(
        &self,
        root: &'a [MenuItem<'a>],
        level: usize,
    ) -> Option<&'a [MenuItem<'a>]> {
        let mut items = root;
        for (parent_level, open) in self.levels[1..=level].iter().enumerate() {
            items = items.get(open.parent)?.opens(parent_level)?;
        }
        Some(items)
    }

    /// Adapts the state to items the application changed: closes the submenus whose item
    /// vanished or was disabled, and forgets highlights and rests on items that cannot hold
    /// them any more.
    pub(super) fn prune(&mut self, root: &[MenuItem<'_>]) {
        let mut open = 1;
        while open < self.depth && self.items_at(root, open).is_some() {
            open += 1;
        }
        self.depth = self.depth.min(open);
        for level in 0..self.depth {
            let items = self.items_at(root, level).unwrap_or_default();
            let fits = |item: Option<usize>| {
                item.is_some_and(|index| {
                    items
                        .get(index)
                        .is_some_and(|item| item.is_active_at(level))
                })
            };
            if !fits(self.levels[level].highlighted) {
                self.levels[level].highlighted = None;
            }
            if self
                .rest
                .is_some_and(|rest| rest.level == level && !fits(Some(rest.item)))
            {
                self.rest = None;
            }
        }
        if self.rest.is_some_and(|rest| rest.level >= self.depth) {
            self.rest = None;
        }
    }

    /// Moves the highlight of `level` to the next item that can be highlighted after the
    /// current one (or before it), wrapping around.
    pub(super) fn step(&mut self, items: &[MenuItem<'_>], level: usize, forward: bool) {
        let count = items.len();
        if count == 0 {
            return;
        }
        let current = self.levels[level]
            .highlighted
            .filter(|index| *index < count);
        let start = match (current, forward) {
            (Some(index), true) => index + 1,
            (Some(index), false) => index + count - 1,
            (None, true) => 0,
            (None, false) => count - 1,
        };
        let next = (0..count)
            .map(|offset| {
                if forward {
                    (start + offset) % count
                } else {
                    (start + count - offset) % count
                }
            })
            .find(|index| items[*index].is_active_at(level));
        if next.is_some() {
            self.levels[level].highlighted = next;
        }
    }

    /// The choice of `item` of `level`.
    pub(super) fn choice(&self, level: usize, item: usize) -> MenuChoice {
        let mut path = [0; MAX_DEPTH];
        for (step, open) in path.iter_mut().zip(&self.levels[1..=level]) {
            *step = open.parent;
        }
        path[level] = item;
        MenuChoice {
            path,
            len: level + 1,
        }
    }
}

/// The item chosen in a menu: its index in its own list, and the indices of the submenus it
/// is in, from the root.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MenuChoice {
    path: [usize; MAX_DEPTH],
    len: usize,
}

impl MenuChoice {
    /// The index of the item in its own list (a submenu's, for a nested item).
    pub fn index(&self) -> usize {
        self.path[self.len - 1]
    }

    /// The indices from the root menu down to the item: `[2, 0]` is the first item of the
    /// submenu of the root's third item.
    pub fn path(&self) -> &[usize] {
        &self.path[..self.len]
    }
}

//! A Properties editor's tabs, in its top bar after the editor type: what it shows of the active
//! object. Each editor keeps its own, saved with the workspace ([`super::Saved`]).
//!
//! - **Object** shows its placement, its curve, its instance and its compositing.
//! - **Modifiers**, for a path object only, shows what changes its geometry, in the order it
//!   applies.
//! - **Paint**, for a path object only, shows its fills, its strokes and the order they paint
//!   in.
//! - **Document** shows how the document is set up, whatever is active: its units and colors.
//!
//! A tab that does not show for the active object (or none) is disabled, and the editor shows
//! the Object tab: the choice stays, so that the next path object shows it again. Choosing a
//! tab changes the editor's own state: no undo step.
//!
//! Each tab shows its icon and its name while the bar has room for all of them; in a narrower
//! bar, or a language writing longer names, only the tab shown keeps its name, then none does.
//! Its tooltip says what it shows.

use koebi_core::{Rect, Vec2};
use koebi_doc::kinds::path_object;
use koebi_doc::{Document, NodeId};
use koebi_i18n::{n_, nc_, tr, trc};
use koebi_icons::IconId;
use koebi_ui::{BarLayout, Button, ButtonGroup, GroupCell, Ui, WidgetId};

/// What a Properties editor shows of the active object.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Tab {
    /// Its placement, curve, instance and compositing.
    #[default]
    Object,
    /// Its geometry modifiers: a path object's.
    Modifiers,
    /// Its fills and strokes: a path object's.
    Paint,
    /// How the document is set up, whatever is active.
    Document,
}

impl Tab {
    /// How many there are.
    pub(crate) const COUNT: usize = 4;

    /// Every tab, in the order the top bar lists them: the active object's, then the
    /// document's.
    pub(crate) const ALL: [Self; Self::COUNT] =
        [Self::Object, Self::Modifiers, Self::Paint, Self::Document];

    /// Its place in [`Self::ALL`]: what it keeps of its own is indexed by it.
    pub(crate) const fn index(self) -> usize {
        self as usize
    }

    /// Its name, to translate in its context ([`Self::text`]).
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Object => n_!("Object"),
            Self::Modifiers => nc_!("geometry", "Modifiers"),
            Self::Paint => n_!("Paint"),
            Self::Document => n_!("Document"),
        }
    }

    /// Its name, translated: the modifiers of a geometry, not those of a key.
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::Modifiers => trc("geometry", self.label()),
            Self::Object | Self::Paint | Self::Document => tr(self.label()),
        }
    }

    /// What it shows, to translate.
    pub(crate) const fn tooltip(self) -> &'static str {
        match self {
            Self::Object => n_!("The active object's placement, curve, instance and compositing"),
            Self::Modifiers => {
                n_!("The active path object's modifiers: what changes its geometry, in order")
            }
            Self::Paint => {
                n_!("The active path object's fills, strokes and the order they paint in")
            }
            Self::Document => n_!("How the document is set up: its units and colors"),
        }
    }

    /// Its icon.
    pub(crate) const fn icon(self) -> IconId {
        match self {
            Self::Object => koebi_icons::modes::OBJECT,
            Self::Modifiers => koebi_icons::modifiers::MODIFIER,
            Self::Paint => koebi_icons::tools::COLORIZE,
            Self::Document => koebi_icons::objects::DOCUMENT,
        }
    }

    /// Its stable name in saved files.
    pub(crate) const fn key(self) -> &'static str {
        match self {
            Self::Object => "object",
            Self::Modifiers => "modifiers",
            Self::Paint => "paint",
            Self::Document => "document",
        }
    }

    /// The tab saved as `key`.
    pub(crate) fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tab| tab.key() == key)
    }

    /// Whether it shows for `active`, the document's active object: Object for any, Modifiers
    /// and Paint for a path object, Document whatever is active.
    pub(crate) fn shows_for(self, document: &Document, active: Option<NodeId>) -> bool {
        match self {
            Self::Object | Self::Document => true,
            Self::Modifiers | Self::Paint => active
                .and_then(|object| document.graph().node(object))
                .is_some_and(|node| node.kind().id() == path_object::KIND.id),
        }
    }

    /// The tab an editor that chose `self` shows for `active`: its own when it shows for it,
    /// the Object tab otherwise.
    pub(crate) fn shown(self, document: &Document, active: Option<NodeId>) -> Self {
        if self.shows_for(document, active) {
            self
        } else {
            Self::Object
        }
    }
}

/// Which tabs show their names: as many as the bar has room for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Named {
    /// Every tab.
    All,
    /// The tab shown alone, the others by their icons.
    Shown,
    /// None: every tab by its icon.
    None,
}

/// Draws the tabs from the left of `bar`, the one shown pressed, each disabled while it does not
/// show for `active`; returns the tab clicked. Each shows its icon and its name while the bar
/// has room for all of them, else only the tab shown keeps its name, else none does: a tab's
/// tooltip says what it shows.
pub(super) fn show(
    ui: &mut Ui<'_>,
    id: WidgetId,
    bar: &mut BarLayout,
    (document, active): (&Document, Option<NodeId>),
    shown: Tab,
) -> Option<Tab> {
    let labels = Tab::ALL.map(Tab::text);
    let cells = |named: Named| -> [GroupCell<'_>; Tab::COUNT] {
        core::array::from_fn(|index| {
            let tab = Tab::ALL[index];
            let button = Button::new(id.with(index as u64))
                .selected(tab == shown)
                .enabled(tab.shows_for(document, active));
            let is_named = match named {
                Named::All => true,
                Named::Shown => tab == shown,
                Named::None => false,
            };
            GroupCell::new(if is_named {
                button.label(labels[index]).leading_icon(tab.icon())
            } else {
                button.icon(tab.icon())
            })
        })
    };
    let group = ButtonGroup::horizontal();
    let room = bar.remaining().width();
    let mut cells = [Named::All, Named::Shown]
        .into_iter()
        .map(cells)
        .find(|cells| group.size(ui, cells).x <= room)
        .unwrap_or_else(|| cells(Named::None));
    let rect = bar.left(group.size(ui, &cells).x);
    let response = group.show(ui, rect, &mut cells);
    if let Some(index) = response.hovered {
        // Under the cell hovered, which spans from the end of those before it to its own.
        let measure = ButtonGroup::horizontal();
        let before = match index {
            0 => 0.0,
            _ => measure.size(ui, &cells[..index]).x,
        };
        let (from, to) = (
            rect.min.x + before,
            rect.min.x + measure.size(ui, &cells[..=index]).x,
        );
        let cell = Rect::from_min_max(Vec2::new(from, rect.min.y), Vec2::new(to, rect.max.y));
        ui.tooltip(id.with(index as u64), tr(Tab::ALL[index].tooltip()), cell);
    }
    response.clicked.map(|index| Tab::ALL[index])
}

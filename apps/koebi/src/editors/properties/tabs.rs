//! A Properties editor's tabs, in its top bar after the editor type: what it shows of the active
//! object. Each editor keeps its own, saved with the workspace ([`super::Saved`]).
//!
//! - **Object** shows its placement, its curve, its instance and its compositing.
//! - **Paint**, for a path object only, shows its fills, its strokes and the order they paint
//!   in. For another object, or none, the button is disabled and the editor shows the Object
//!   tab: the choice stays, so that the next path object shows its paints again.
//!
//! Choosing a tab changes the editor's own state: no undo step. Modifiers and Document join them
//! (#380, parts 4 and 5).

use koebi_core::{Rect, Vec2};
use koebi_doc::kinds::path_object;
use koebi_doc::{Document, NodeId};
use koebi_i18n::{n_, tr};
use koebi_icons::IconId;
use koebi_ui::{BarLayout, Button, ButtonGroup, GroupCell, Ui, WidgetId};

/// What a Properties editor shows of the active object.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Tab {
    /// Its placement, curve, instance and compositing.
    #[default]
    Object,
    /// Its fills and strokes: a path object's.
    Paint,
}

impl Tab {
    /// How many there are.
    pub(crate) const COUNT: usize = 2;

    /// Every tab, in the order the top bar lists them.
    pub(crate) const ALL: [Self; Self::COUNT] = [Self::Object, Self::Paint];

    /// Its place in [`Self::ALL`]: what it keeps of its own is indexed by it.
    pub(crate) const fn index(self) -> usize {
        self as usize
    }

    /// Its name, to translate.
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Object => n_!("Object"),
            Self::Paint => n_!("Paint"),
        }
    }

    /// What it shows, to translate.
    pub(crate) const fn tooltip(self) -> &'static str {
        match self {
            Self::Object => n_!("The active object's placement, curve, instance and compositing"),
            Self::Paint => {
                n_!("The active path object's fills, strokes and the order they paint in")
            }
        }
    }

    /// Its icon.
    pub(crate) const fn icon(self) -> IconId {
        match self {
            Self::Object => koebi_icons::modes::OBJECT,
            Self::Paint => koebi_icons::tools::COLORIZE,
        }
    }

    /// Its stable name in saved files.
    pub(crate) const fn key(self) -> &'static str {
        match self {
            Self::Object => "object",
            Self::Paint => "paint",
        }
    }

    /// The tab saved as `key`.
    pub(crate) fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tab| tab.key() == key)
    }

    /// Whether it shows for `active`, the document's active object: Object for any, Paint for
    /// a path object.
    pub(crate) fn shows_for(self, document: &Document, active: Option<NodeId>) -> bool {
        match self {
            Self::Object => true,
            Self::Paint => active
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

/// Draws the tabs from the left of `bar`, the one shown pressed, each disabled while it does not
/// show for `active`; returns the tab clicked.
pub(super) fn show(
    ui: &mut Ui<'_>,
    id: WidgetId,
    bar: &mut BarLayout,
    (document, active): (&Document, Option<NodeId>),
    shown: Tab,
) -> Option<Tab> {
    let labels = Tab::ALL.map(|tab| tr(tab.label()));
    let mut cells: [GroupCell<'_>; Tab::COUNT] = core::array::from_fn(|index| {
        let tab = Tab::ALL[index];
        GroupCell::new(
            Button::new(id.with(index as u64))
                .label(labels[index])
                .leading_icon(tab.icon())
                .selected(tab == shown)
                .enabled(tab.shows_for(document, active)),
        )
    });
    let group = ButtonGroup::horizontal();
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

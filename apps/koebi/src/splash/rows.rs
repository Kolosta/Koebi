//! The rows of the splash screen the arrows move through, in their order: the presets, the
//! modules, the recent documents, then the links. The pointer highlights them too.

use koebi_ui::WidgetId;

use super::{ID, Link, Splash};
use crate::editors::presets::Preset;
use crate::modules;

/// A row the arrows move through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Row {
    Preset(Preset),
    /// The module at this place in [`modules::ALL`].
    Module(usize),
    /// The recent document at this place in the list.
    Recent(usize),
    Link(Link),
}

/// The place of the first module's row in the arrows' order.
pub(super) const FIRST_MODULE: usize = Preset::ALL.len();

/// The place of the first recent document's row in the arrows' order.
pub(super) const FIRST_RECENT: usize = FIRST_MODULE + modules::ALL.len();

/// The widget of the row at `index`, in the order the arrows go through them.
pub(super) fn row_id(index: usize) -> WidgetId {
    ID.with(10 + index as u64)
}

/// The buttons of the recent document's row at `index`: its pin, and the one removing it.
pub(super) fn pin_id(index: usize) -> WidgetId {
    row_id(index).with(1)
}

pub(super) fn remove_id(index: usize) -> WidgetId {
    row_id(index).with(2)
}

impl Splash {
    /// How many rows the arrows go through.
    pub(super) fn rows(&self) -> usize {
        FIRST_RECENT + self.recent.len() + Link::ALL.len()
    }

    /// The row at `index` in the arrows' order.
    pub(super) fn row_at(&self, index: usize) -> Option<Row> {
        let links = FIRST_RECENT + self.recent.len();
        if index < FIRST_MODULE {
            Some(Row::Preset(Preset::ALL[index]))
        } else if index < FIRST_RECENT {
            Some(Row::Module(index - FIRST_MODULE))
        } else if index < links {
            Some(Row::Recent(index - FIRST_RECENT))
        } else {
            Link::ALL.get(index - links).copied().map(Row::Link)
        }
    }

    /// The place of `row` in the arrows' order.
    pub(super) fn index_of(&self, row: Row) -> Option<usize> {
        match row {
            Row::Preset(preset) => Preset::ALL.iter().position(|known| *known == preset),
            Row::Module(at) => (at < modules::ALL.len()).then_some(FIRST_MODULE + at),
            Row::Recent(at) => (at < self.recent.len()).then_some(FIRST_RECENT + at),
            Row::Link(link) => Link::ALL
                .iter()
                .position(|known| *known == link)
                .map(|offset| FIRST_RECENT + self.recent.len() + offset),
        }
    }

    /// The row highlighted, if any.
    #[cfg(test)]
    pub(super) fn highlighted(&self) -> Option<Row> {
        self.highlighted.and_then(|index| self.row_at(index))
    }

    /// Where `row` lay in the last frame.
    #[cfg(test)]
    pub(super) fn laid(&self, row: Row) -> koebi_core::Rect {
        self.index_of(row)
            .and_then(|index| self.laid.get(index).copied())
            .unwrap_or(koebi_core::Rect::ZERO)
    }
}

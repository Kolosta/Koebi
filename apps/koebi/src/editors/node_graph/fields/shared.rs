//! A menu or a picker the node fields share: open for one field at a time, the others showing
//! closed, and closed when its field is no longer drawn.

use koebi_ui::{ColorFieldState, MenuState, WidgetId};

/// A menu or a picker the fields share, open for one of them at a time.
#[derive(Clone, Debug, Default)]
pub(super) struct Shared<S> {
    /// Its state: open for field `of`, or closed, which the other fields show with.
    pub(super) state: S,
    /// The field it is open for.
    of: Option<WidgetId>,
    /// Whether that field was drawn this frame.
    is_drawn: bool,
}

/// The state of a menu or a picker, open or closed.
pub(super) trait Opens: Default {
    /// Whether it is open.
    fn is_open(&self) -> bool;
}

impl Opens for MenuState {
    fn is_open(&self) -> bool {
        Self::is_open(self)
    }
}

impl Opens for ColorFieldState {
    fn is_open(&self) -> bool {
        Self::is_open(self)
    }
}

impl<S: Opens> Shared<S> {
    /// Whether field `id` shows with the state: it is open for it, or for none.
    pub(super) fn is_its(&self, id: WidgetId) -> bool {
        !self.state.is_open() || self.of == Some(id)
    }

    /// The field it is open for, if any.
    #[cfg(test)]
    pub(super) fn open(&self) -> Option<WidgetId> {
        self.of.filter(|_| self.state.is_open())
    }

    /// Notes that field `id` was shown with the state this frame, which it left open or not.
    pub(super) fn shown(&mut self, id: WidgetId) -> bool {
        let is_open = self.state.is_open();
        if is_open {
            self.of = Some(id);
            self.is_drawn = true;
        }
        is_open
    }

    /// Closes it when it is open for a field not drawn this frame.
    pub(super) fn settle(&mut self) {
        if !core::mem::take(&mut self.is_drawn) && self.state.is_open() {
            *self = Self::default();
        }
    }
}

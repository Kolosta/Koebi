//! What the editors of panels share (the Properties editor, the Fill and Stroke editors): a
//! column of collapsible panels in a vertical scroll area ([`Column`]), stacked down it a gap
//! apart ([`Stack`]), their rows inset by the panels' padding ([`group`]).
//!
//! - **The column** keeps its scroll position and the height its panels took on the last frame,
//!   which the scroll area scrolls: a frame whose panels take another height asks for the next.
//! - **A margin** lies around the panels: above the first, below the last and on both sides.

use koebi_core::{Rect, Vec2};
use koebi_ui::{CollapsiblePanel, PropertyGroup, ScrollAxes, ScrollState, Ui, WidgetId};

/// `rect` inset by the panels' padding on both sides: where a panel's rows lie.
pub(crate) fn inset(ui: &Ui<'_>, rect: Rect) -> Rect {
    let padding = ui.styles().panel.padding;
    Rect::from_min_max(
        Vec2::new(rect.min.x + padding, rect.min.y),
        Vec2::new((rect.max.x - padding).max(rect.min.x + padding), rect.max.y),
    )
}

/// The rows of a property group inset by the panels' padding in `rect`.
pub(crate) fn group<'a>(ui: &Ui<'a>, rect: Rect) -> PropertyGroup<'a> {
    PropertyGroup::new(ui, inset(ui, rect))
}

/// The height a panel lays its content out in: the content measures what it uses.
pub(crate) const UNBOUNDED: f32 = 1.0e6;

/// Panels stacked down a column, `gap` apart.
pub(crate) struct Stack {
    /// The panels' left edge.
    pub(crate) left: f32,
    /// Their right edge.
    pub(crate) right: f32,
    /// Where the next one goes.
    pub(crate) y: f32,
    /// Between two.
    pub(crate) gap: f32,
}

impl Stack {
    /// The rect of a block `height` high below the previous one, which it takes.
    pub(crate) fn take(&mut self, height: f32) -> Rect {
        let rect = Rect::from_min_max(
            Vec2::new(self.left, self.y),
            Vec2::new(self.right, self.y + height),
        );
        self.y += height + self.gap;
        rect
    }

    /// Shows `panel` below the previous one, `add` drawing its content.
    pub(crate) fn panel(
        &mut self,
        ui: &mut Ui<'_>,
        panel: CollapsiblePanel<'_>,
        add: impl FnOnce(&mut Ui<'_>, Rect) -> f32,
    ) {
        let at = Rect::from_min_max(
            Vec2::new(self.left, self.y),
            Vec2::new(self.right, self.y + UNBOUNDED),
        );
        self.y += panel.show(ui, at, add).height + self.gap;
    }
}

/// A column of panels in a vertical scroll area: its scroll position, and the height its
/// panels took on the last frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Column {
    scroll: ScrollState,
    height: f32,
}

impl Default for Column {
    fn default() -> Self {
        Self {
            scroll: ScrollState::new(),
            height: 0.0,
        }
    }
}

impl Column {
    /// The height its panels took on the last frame, margins included.
    #[cfg(test)]
    pub(crate) const fn height(&self) -> f32 {
        self.height
    }

    /// Shows the column in `rect`, its scroll area under `id`: `add` stacks its panels down
    /// `stack`, `margin` inside the column's edges.
    pub(crate) fn show(
        &mut self,
        ui: &mut Ui<'_>,
        (id, rect, margin): (WidgetId, Rect, f32),
        add: impl FnOnce(&mut Ui<'_>, &mut Stack),
    ) {
        let content = Vec2::new(rect.width(), self.height);
        let height = ui.scroll_area(
            id,
            rect,
            &mut self.scroll,
            content,
            ScrollAxes::Vertical,
            |ui, area| {
                let top = area.origin.y;
                let mut stack = Stack {
                    left: area.origin.x + margin,
                    right: area.viewport.max.x - margin,
                    y: top + margin,
                    gap: ui.styles().collapsible_panel.gap,
                };
                add(ui, &mut stack);
                // The same margin below the last panel as above the first.
                stack.y - stack.gap + margin - top
            },
        );
        if (height - self.height).abs() > 0.01 {
            // The scroll area took the last frame's height: the next frame scrolls the new one.
            ui.request_redraw_at(ui.input().time());
        }
        self.height = height;
    }
}

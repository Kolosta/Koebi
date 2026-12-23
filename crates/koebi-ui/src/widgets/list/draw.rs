//! Drawing a list: rows with their zebra and state backgrounds, dots, lines, fold arrows,
//! marks, labels and counts, the field of a row being renamed; the drop preview; the dragged
//! rows' label near the pointer.

use crate::icon::icon_bounds;
use core::f32::consts::FRAC_PI_2;

use koebi_core::input::CursorShape;
use koebi_core::{Color, Rect, Vec2};
use koebi_render::RectPrimitive;

use super::layout::{Preview, Row, decimal};
use super::state::ListState;
use super::{
    BACKGROUND, FOLDS, ItemMark, ListContextMenu, ListDelegate, ListItem, ListOptions,
    ListResponse, ListSelection, ListStyle, Metrics, RENAME, ROWS, TreeGuide, primary_held,
};
use crate::id::WidgetId;
use crate::input::PointerButton;
use crate::text::Align;
use crate::ui::Ui;
use crate::widgets::text_field::{EditEnd, TextField};

/// The deepest level whose line keeps the look its parent asks for; deeper ones are plain.
const MAX_GUIDES: usize = 32;

/// `color` at `opacity` of its alpha.
fn fade(color: Color, opacity: f32) -> Color {
    color.with_alpha(color.a * opacity)
}

/// Where a row lies: its position among the rows, its rectangle, and the top of the content.
#[derive(Clone, Copy)]
struct RowPlace {
    position: usize,
    rect: Rect,
    origin: f32,
}

impl Preview {
    /// The rectangle of the preview in a list's content scrolled to `origin`.
    fn rect(self, origin: Vec2, viewport: Rect, metrics: Metrics, style: &ListStyle) -> Rect {
        match self {
            Self::Line { y, depth } => {
                let x = metrics.start + f32::from(depth) * metrics.indent;
                let half = style.drop_line_width * 0.5;
                Rect::from_min_max(
                    Vec2::new(x, origin.y + y - half),
                    Vec2::new(viewport.max.x - style.padding, origin.y + y + half),
                )
            }
            Self::Frame { top } => Rect::from_min_max(
                Vec2::new(viewport.min.x, origin.y + top),
                Vec2::new(viewport.max.x, origin.y + top + metrics.row_height),
            )
            .inset(style.drop_frame_width * 0.5),
        }
    }
}

impl Ui<'_> {
    /// The rows in the viewport of a list scrolled to `origin`, their interaction, and the
    /// drop preview.
    #[allow(clippy::too_many_arguments, reason = "the parts of one list")]
    pub(super) fn list_rows(
        &mut self,
        id: WidgetId,
        origin: Vec2,
        viewport: Rect,
        state: &mut ListState,
        items: &[ListItem<'_>],
        options: &ListOptions,
        delegate: &mut impl ListDelegate,
        metrics: Metrics,
        response: &mut ListResponse,
    ) {
        let style = self.styles().list;
        // The empty space: a press clears the selection, a secondary press asks for a menu.
        let background = self.interact(id.with(BACKGROUND), viewport);
        let modifiers = self.input().modifiers();
        if background.pressed
            && options.selection != ListSelection::None
            && !primary_held(modifiers)
            && !modifiers.shift()
            && (!state.selected.is_empty() || state.active.is_some())
        {
            state.clear_selection();
            response.selection_changed = true;
        }
        if background.secondary_pressed && state.drag.is_none() {
            response.context_menu = Some(ListContextMenu {
                at: self
                    .button_press_position(PointerButton::Secondary)
                    .unwrap_or_default(),
                row: None,
            });
        }

        // The pressed row holds the pointer for the whole drag, even scrolled out of view.
        let holder = state.drag.map(|drag| drag.row);
        let cursor = match state.drag {
            Some(drag) if drag.started && !drag.cancelled && drag.target.is_some() => {
                CursorShape::Move
            }
            Some(drag) if drag.started && !drag.cancelled => CursorShape::NotAllowed,
            _ => CursorShape::Default,
        };
        let mut held = false;
        // The look of each ancestor's line, for the row being drawn: the last row seen at a
        // level is its ancestor at that level.
        let mut guides = [TreeGuide::Line; MAX_GUIDES];
        for position in 0..state.rows.len() {
            let row = state.rows[position];
            let item = &items[row.item];
            if let Some(guide) = guides.get_mut(usize::from(item.depth)) {
                *guide = item.guide;
            }
            let top = origin.y + row.top;
            let bottom = top + metrics.row_height;
            let cut = bottom.min(origin.y + row.clip);
            if cut <= top || cut <= viewport.min.y || top >= viewport.max.y {
                continue;
            }
            let rect = Rect::from_min_max(
                Vec2::new(viewport.min.x, top),
                Vec2::new(viewport.max.x, bottom),
            );
            let shown = Rect::from_min_max(rect.min, Vec2::new(rect.max.x, cut));
            if options.zebra {
                let color = style.zebra[position % 2];
                if color.a > 0.0 {
                    self.scene.push_rect(&RectPrimitive::new(shown, color));
                }
            }
            let mut hovered = false;
            if !row.leaving {
                let row_id = id.with(ROWS).with(item.id);
                let input = if holder == Some(item.id) {
                    held = true;
                    self.interact_with_cursor(row_id, shown, cursor)
                } else {
                    self.interact(row_id, shown)
                };
                hovered = input.hovered;
                self.list_row_input(state, options, item, input, response);
            }
            let selectable = options.selection != ListSelection::None;
            let active = selectable && state.active == Some(item.id);
            let selected = selectable && state.is_selected(item.id);
            // A found row lies on the search's colors, at rest too.
            let found = &style.found;
            let [rest, hover, chosen, chosen_hover, current, current_hover] = if item.found {
                [
                    Some(found.background),
                    Some(found.hover),
                    Some(found.selected),
                    Some(found.selected_hover),
                    Some(found.active),
                    Some(found.active_hover),
                ]
            } else {
                [
                    None,
                    Some(style.hover),
                    Some(style.selected),
                    Some(style.selected_hover),
                    Some(style.active),
                    Some(style.active_hover),
                ]
            };
            let highlight = match (active, selected, hovered) {
                (true, _, false) => current,
                (true, _, true) => current_hover,
                (false, true, false) => chosen,
                (false, true, true) => chosen_hover,
                (false, false, true) => hover,
                (false, false, false) => rest,
            };
            if let Some(color) = highlight {
                let margin = Vec2::new(
                    style.highlight_margin_horizontal,
                    style.highlight_margin_vertical,
                );
                let inside = Rect::from_min_max(shown.min + margin, shown.max - margin);
                self.scene.push_rect(
                    &RectPrimitive::new(inside, color).with_corner_radius(style.highlight_radius),
                );
            }
            let place = RowPlace {
                position,
                rect,
                origin: origin.y,
            };
            if cut < bottom {
                // A row of an animating fold: cut at the fold's edge.
                self.clipped(shown, |ui| {
                    ui.list_row_content(
                        id, state, items, options, delegate, metrics, place, &guides,
                    );
                });
            } else {
                self.list_row_content(id, state, items, options, delegate, metrics, place, &guides);
            }
        }
        if let Some(row) = holder
            && !held
        {
            self.interact_with_cursor(id.with(ROWS).with(row), Rect::ZERO, cursor);
        }

        if let Some(drag) = state.drag
            && drag.started
            && !drag.cancelled
            && let Some((_, preview)) = drag.target
        {
            let rect = preview.rect(origin, viewport, metrics, &style);
            let primitive = match preview {
                Preview::Line { .. } => RectPrimitive::new(rect, style.drop_line)
                    .with_corner_radius(style.drop_line_width * 0.5),
                Preview::Frame { .. } => RectPrimitive::new(rect, Color::TRANSPARENT)
                    .with_border(style.drop_frame_width, style.drop_frame)
                    .with_corner_radius(style.drop_frame_radius),
            };
            self.scene.push_rect(&primitive);
        }
    }

    /// One piece of the line along the children of a row, between `top` and `bottom`, over
    /// the columns `span`. The dashes of a dotted line lie at multiples of their period from
    /// `origin`, so that they continue from one row to the next.
    fn guide_piece(
        &mut self,
        guide: TreeGuide,
        span: (f32, f32),
        top: f32,
        bottom: f32,
        origin: f32,
    ) {
        let style = self.styles().list;
        let piece =
            |from: f32, to: f32| Rect::from_min_max(Vec2::new(span.0, from), Vec2::new(span.1, to));
        let plain = match guide {
            TreeGuide::Line => style.line,
            TreeGuide::Color(color) => color,
            TreeGuide::Dotted => {
                let period = (style.line_dash + style.line_gap).max(1.0);
                let mut at = origin + ((top - origin) / period).floor() * period;
                while at < bottom {
                    let (from, to) = (at.max(top), (at + style.line_dash).min(bottom));
                    if to > from {
                        self.scene
                            .push_rect(&RectPrimitive::new(piece(from, to), style.line_dotted));
                    }
                    at += period;
                }
                return;
            }
        };
        self.scene
            .push_rect(&RectPrimitive::new(piece(top, bottom), plain));
    }

    /// The content of the row at `place`: lines, fold arrow, mark, end items, label and count.
    #[allow(clippy::too_many_arguments, reason = "the parts of one list")]
    fn list_row_content(
        &mut self,
        id: WidgetId,
        state: &mut ListState,
        items: &[ListItem<'_>],
        options: &ListOptions,
        delegate: &mut impl ListDelegate,
        metrics: Metrics,
        place: RowPlace,
        guides: &[TreeGuide; MAX_GUIDES],
    ) {
        let RowPlace {
            position,
            rect,
            origin,
        } = place;
        let styles = self.styles();
        let style = styles.list;
        let row: Row = state.rows[position];
        let item = &items[row.item];
        let depth = if options.tree { item.depth } else { 0 };
        let indent = metrics.indent;

        if options.tree && options.lines {
            // A line along the children of each ancestor, through the middle of its arrow's
            // slot where the tip of the open arrow points, leaving room below the ancestor and
            // after its last child.
            let depth_at =
                |position: usize| state.rows.get(position).map(|row| items[row.item].depth);
            let previous = position.checked_sub(1).and_then(depth_at);
            let next = depth_at(position + 1).unwrap_or(0);
            for level in 0..depth {
                let axis = metrics.start + f32::from(level) * indent + indent * 0.5;
                let span = self.pixel_columns(axis, style.line_width);
                let top = if previous == Some(level) {
                    rect.min.y + style.line_inset
                } else {
                    rect.min.y
                };
                let bottom = if next <= level {
                    rect.max.y - style.line_inset
                } else {
                    rect.max.y
                };
                if bottom > top {
                    let guide = guides
                        .get(usize::from(level))
                        .copied()
                        .unwrap_or(TreeGuide::Line);
                    self.guide_piece(guide, span, top, bottom, origin);
                }
            }
        }

        let slot = metrics.start + f32::from(depth) * indent;
        let mut x = slot + indent;
        if row.parent {
            let slot = Rect::from_min_max(
                Vec2::new(slot, rect.min.y),
                Vec2::new(slot + indent, rect.max.y),
            );
            // Centered on the pixels of the line along its children, below its tip.
            let bounds = self.centered_on_line(slot, style.fold_size, style.line_width);
            self.icon_rotated(
                bounds,
                koebi_icons::interface::CHEVRON_RIGHT,
                style.fold_color,
                row.openness * FRAC_PI_2,
            );
            // On the press, as panels do: a fold follows the hand.
            if !row.leaving && self.interact(id.with(FOLDS).with(item.id), slot).pressed {
                let folded = !state.is_folded(item.id);
                if self.input().modifiers().shift() {
                    state.fold_subtree(items, row.item, folded);
                } else {
                    state.fold_animated(item.id, folded);
                }
            }
        }

        if options.dots && item.dot {
            let center = Vec2::new(metrics.start - style.dot_slot * 0.5, rect.center().y);
            let half = Vec2::splat(style.dot_size * 0.5);
            self.scene.push_rect(
                &RectPrimitive::new(Rect::from_min_max(center - half, center + half), style.dot)
                    .with_corner_radius(style.dot_size * 0.5),
            );
        }

        let moving = state.is_dragging()
            && state
                .dragged_ranges
                .iter()
                .any(|&(start, end)| (start..end).contains(&row.item));
        // What the row shows, faded when it is dragged or dimmed.
        let opacity = if moving { style.drag_opacity } else { 1.0 }
            * if item.dimmed {
                style.dimmed_opacity
            } else {
                1.0
            };
        let ink = fade(style.label, opacity);
        let icon_size = styles.icon.size;
        let mark_slot = Rect::from_min_max(
            Vec2::new(x, rect.min.y),
            Vec2::new(x + icon_size, rect.max.y),
        );
        match item.mark {
            ItemMark::None => {}
            ItemMark::Icon(icon) => {
                self.icon(icon_bounds(mark_slot, icon_size), icon, ink);
                x += icon_size + style.gap;
            }
            ItemMark::Tinted(icon, color) => {
                self.icon(
                    icon_bounds(mark_slot, icon_size),
                    icon,
                    fade(color, opacity),
                );
                x += icon_size + style.gap;
            }
            ItemMark::Color(color) => {
                self.scene.push_rect(
                    &RectPrimitive::new(
                        icon_bounds(mark_slot, style.swatch_size),
                        fade(color, opacity),
                    )
                    .with_corner_radius(style.swatch_radius),
                );
                x += icon_size + style.gap;
            }
        }

        // Clear of the scrollbar, which lies over the rows and takes the pointer there.
        let end = rect.max.x - style.padding.max(styles.scroll.margin);
        let used = delegate.row_end(
            self,
            item,
            Rect::from_min_max(Vec2::new(x, rect.min.y), Vec2::new(end, rect.max.y)),
        );
        let label_end = if used > 0.0 {
            end - used - style.gap
        } else {
            end
        };
        if let Some((renamed, started)) = state.renaming
            && renamed == item.id
            && !row.leaving
        {
            self.list_rename(
                id,
                state,
                item.id,
                started,
                Rect::from_min_max(
                    Vec2::new(x, rect.min.y),
                    Vec2::new(label_end.max(x), rect.max.y),
                ),
            );
            return;
        }
        let mut digits = [0; 20];
        let count = (options.counts && row.hidden > 0).then(|| decimal(row.hidden, &mut digits));
        let count_width = count.map_or(0.0, |count| self.text_width(count, &styles.text.detail));
        let room = (label_end
            - x
            - if count.is_some() {
                count_width + style.gap
            } else {
                0.0
            })
        .max(0.0);
        // A found row's label in the search's color, the active one's on its fill; its icon
        // keeps its own.
        let active = options.selection != ListSelection::None && state.active == Some(item.id);
        let text = match (item.found, active) {
            (true, true) => fade(style.found.active_label, opacity),
            (true, false) => fade(style.found.label, opacity),
            (false, _) => ink,
        };
        let drawn = self.label(
            item.label,
            Rect::from_min_max(Vec2::new(x, rect.min.y), Vec2::new(x + room, rect.max.y)),
            &styles.text.label,
            text,
            Align::Start,
        );
        if let Some(count) = count {
            let start = x + drawn + style.gap;
            self.label(
                count,
                Rect::from_min_max(
                    Vec2::new(start, rect.min.y),
                    Vec2::new(start + count_width, rect.max.y),
                ),
                &styles.text.detail,
                fade(style.count, opacity),
                Align::Start,
            );
        }
    }

    /// The field renaming row `row` over `rect`, where its label lies; its edit `started`
    /// in an earlier frame. Enter (or a press elsewhere) keeps the text, Escape ends the rename
    /// without a change.
    fn list_rename(
        &mut self,
        id: WidgetId,
        state: &mut ListState,
        row: u64,
        started: bool,
        rect: Rect,
    ) {
        let field = id.with(RENAME).with(row);
        if !started {
            self.edit_text_field(field);
            state.renaming = Some((row, true));
        }
        // The text moves into the field and back: its storage stays the list's.
        let mut text = core::mem::take(&mut state.rename_text);
        let edited = TextField::new(field, &mut text).show(self, rect);
        state.rename_text = text;
        state.rename_drawn = true;
        match edited.ended {
            Some(EditEnd::Confirmed) => {
                state.renaming = None;
                state.renamed = Some(row);
            }
            Some(EditEnd::Cancelled) => state.renaming = None,
            // A field that stopped editing without saying how: nothing changes.
            None if started && !edited.editing => state.renaming = None,
            None => {}
        }
    }

    /// The label of the dragged rows below and right of the pointer (the drop preview stays
    /// in sight), with their number when there are several.
    pub(super) fn list_ghost(
        &mut self,
        state: &ListState,
        items: &[ListItem<'_>],
        metrics: Metrics,
    ) {
        if !state.is_dragging() {
            return;
        }
        let (Some(point), Some(first)) = (self.pointer(), state.dragged.first()) else {
            return;
        };
        let Some(label) = items
            .iter()
            .find(|item| item.id == *first)
            .map(|item| item.label)
        else {
            return;
        };
        let styles = self.styles();
        let style = styles.list;
        let mut digits = [0; 20];
        let count = (state.dragged.len() > 1).then(|| decimal(state.dragged.len(), &mut digits));
        let label_width = self
            .text_width(label, &styles.text.label)
            .min(metrics.row_height * 12.0);
        let count_width = count.map_or(0.0, |count| {
            self.text_width(count, &styles.text.detail) + style.gap
        });
        let ghost = Rect::from_origin_size(
            Vec2::new(point.x + style.indent, point.y + metrics.row_height * 0.5),
            Vec2::new(
                label_width + count_width + 2.0 * style.padding,
                metrics.row_height,
            ),
        );
        self.scene.push_rect(
            &RectPrimitive::new(ghost, fade(style.drag_background, style.drag_opacity))
                .with_corner_radius(style.drop_frame_radius),
        );
        let text = Rect::from_min_max(
            Vec2::new(ghost.min.x + style.padding, ghost.min.y),
            Vec2::new(ghost.min.x + style.padding + label_width, ghost.max.y),
        );
        let ink = fade(style.label, style.drag_opacity);
        self.label(label, text, &styles.text.label, ink, Align::Start);
        if let Some(count) = count {
            let rect = Rect::from_min_max(
                Vec2::new(text.max.x + style.gap, ghost.min.y),
                Vec2::new(ghost.max.x - style.padding, ghost.max.y),
            );
            let ink = fade(style.count, style.drag_opacity);
            self.label(count, rect, &styles.text.detail, ink, Align::Start);
        }
    }
}

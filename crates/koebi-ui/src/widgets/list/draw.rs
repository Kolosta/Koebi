//! Drawing a list: rows with their zebra and state backgrounds, dots, lines, fold arrows,
//! marks, labels and counts, the field of a row being renamed; the drop preview; the dragged
//! rows' label near the pointer.

use crate::icon::icon_bounds;
use core::f32::consts::FRAC_PI_2;

use koebi_core::input::CursorShape;
use koebi_core::{Color, Extent, Rect, Vec2};
use koebi_render::{Corners, ImagePrimitive, RectPrimitive};

use super::layout::{Preview, Row, decimal};
use super::state::ListState;
use super::summary::RowSummary;
use super::{
    BACKGROUND, DropPlace, FOLDS, ItemMark, ListContextMenu, ListDelegate, ListItem, ListOptions,
    ListResponse, ListSelection, ListStyle, Metrics, RENAME, ROWS, TreeGuide, primary_held,
};
use crate::id::WidgetId;
use crate::input::PointerButton;
use crate::text::Align;
use crate::ui::Ui;
use crate::widgets::swatch::checkerboard;
use crate::widgets::text_field::{EditEnd, TextField};

/// The deepest level whose line keeps the look its parent asks for; deeper ones are plain.
const MAX_GUIDES: usize = 32;

/// `color` at `opacity` of its alpha.
fn fade(color: Color, opacity: f32) -> Color {
    color.with_alpha(color.a * opacity)
}

/// Where a row lies: its position among the rows, its rectangle, and the top of the content;
/// whether the rows dragged go onto its preview.
#[derive(Clone, Copy)]
struct RowPlace {
    position: usize,
    rect: Rect,
    origin: f32,
    onto: bool,
}

/// The line between rows at `y` from the top of a list's content scrolled to `origin`,
/// indented for `depth`.
fn drop_line(
    (y, depth): (f32, u16),
    origin: Vec2,
    viewport: Rect,
    metrics: Metrics,
    style: &ListStyle,
) -> Rect {
    let x = metrics.start + f32::from(depth) * metrics.indent;
    let half = style.drop_line_width * 0.5;
    Rect::from_min_max(
        Vec2::new(x, origin.y + y - half),
        Vec2::new(viewport.max.x - style.padding, origin.y + y + half),
    )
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
        // The empty space: a press clears the selection, a secondary press asks for a menu; a
        // crosshair while rows are picked, which leaves the selection as it is.
        let background = if options.picking {
            let picking = CursorShape::Crosshair;
            self.interact_with_cursor(id.with(BACKGROUND), viewport, picking)
        } else {
            self.interact(id.with(BACKGROUND), viewport)
        };
        let modifiers = self.input().modifiers();
        if background.pressed
            && !options.picking
            && options.selection != ListSelection::None
            && !primary_held(modifiers)
            && !modifiers.shift()
            && (!state.selected.is_empty() || state.active.is_some())
        {
            state.clear_selection();
            response.selection_changed = true;
        }
        if background.secondary_pressed && state.drag.is_none() && !options.picking {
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
        // Where the dragged rows would go: a line between rows, or the row they go into.
        let target = state
            .drag
            .filter(|drag| drag.started && !drag.cancelled)
            .and_then(|drag| drag.target);
        let into = match target {
            Some((DropPlace::Into(id), Some(Preview::Into { top }))) => Some((id, top)),
            _ => None,
        };
        // Or the row whose preview they go onto.
        let onto = match target {
            Some((DropPlace::OnPreview(id), Some(Preview::Onto { .. }))) => Some(id),
            _ => None,
        };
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
                } else if options.picking {
                    self.interact_with_cursor(row_id, shown, CursorShape::Crosshair)
                } else {
                    self.interact(row_id, shown)
                };
                if options.picking {
                    // Only a row that may be picked lights, and a click picks it.
                    let pickable = delegate.can_pick(item.id);
                    hovered = input.hovered && pickable;
                    if input.clicked && pickable {
                        response.picked = Some(item.id);
                    }
                } else {
                    hovered = input.hovered;
                    let draggable = input.pressed && delegate.can_drag(item.id);
                    self.list_row_input(state, (options, draggable), item, input, response);
                }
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
                // The row dragged rows would go into stands out, whatever its state.
                _ if !row.leaving && into.is_some_and(|(id, _)| id == item.id) => {
                    Some(style.drop_target)
                }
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
                onto: !row.leaving && onto == Some(item.id),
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

        // A single row sliding shows where it lands by the room the rows make, and no line.
        if state.lift.is_none()
            && let Some((_, Some(Preview::Line { y, depth }))) = target
        {
            let rect = drop_line((y, depth), origin, viewport, metrics, &style);
            self.scene.push_rect(
                &RectPrimitive::new(rect, style.drop_line)
                    .with_corner_radius(style.drop_line_width * 0.5),
            );
        }
        let into = into.map(|(_, top)| origin.y + top);
        self.list_sliding_row(state, items, delegate, metrics, (viewport, into));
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
            onto,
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
        let marked = x;
        x = self.list_mark(item, delegate, (x, onto), rect, opacity);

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
        // What a folded row holds by kind, as the delegate counts it; else how many rows it
        // hides.
        let mut summary = RowSummary::default();
        if row.hidden > 0 {
            delegate.summarize_folded(item, &mut summary);
        }
        let mut digits = [0; 20];
        let count = (summary.is_empty() && options.counts && row.hidden > 0)
            .then(|| decimal(row.hidden, &mut digits));
        let after = if summary.is_empty() {
            count.map(|count| self.text_width(count, &styles.text.detail))
        } else {
            Some(self.list_summary_width(&summary, false))
        };
        let room = (label_end - x - after.map_or(0.0, |width| width + style.gap)).max(0.0);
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
        if item.struck {
            // Across the mark and the label, through the row's middle.
            let width = style.strike_width;
            let line = self.pixel_grid().snap_rect(Rect::from_min_max(
                Vec2::new(marked, rect.center().y - width * 0.5),
                Vec2::new(x + drawn, rect.center().y + width * 0.5),
            ));
            self.scene.push_rect(&RectPrimitive::new(line, text));
        }
        // Never past the room left before the row's end items.
        let start = x + drawn + style.gap;
        let after = Rect::from_min_max(
            Vec2::new(start, rect.min.y),
            Vec2::new(
                (start + after.unwrap_or(0.0)).min(label_end.max(start)),
                rect.max.y,
            ),
        );
        if let Some(count) = count {
            self.label(
                count,
                after,
                &styles.text.detail,
                fade(style.count, opacity),
                Align::Start,
            );
        } else if !summary.is_empty() {
            self.list_summary(&summary, after, false, opacity);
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

    /// The mark before `item`'s label (an icon, a color, a preview `delegate` gives) at `x` in
    /// the row `rect`, at `opacity`, then its badges; returns where the label starts. A preview
    /// dragged rows would go onto (`targeted`) stands out.
    pub(super) fn list_mark(
        &mut self,
        item: &ListItem<'_>,
        delegate: &mut impl ListDelegate,
        (x, targeted): (f32, bool),
        rect: Rect,
        opacity: f32,
    ) -> f32 {
        let mut after = self.list_mark_alone(item, delegate, (x, targeted), rect, opacity);
        let styles = self.styles();
        let icon_size = styles.icon.size;
        for &badge in item.badges.iter().flatten() {
            let slot = Rect::from_min_max(
                Vec2::new(after, rect.min.y),
                Vec2::new(after + icon_size, rect.max.y),
            );
            self.icon(
                icon_bounds(slot, icon_size),
                badge,
                fade(styles.list.label, opacity),
            );
            after += icon_size + styles.list.gap;
        }
        after
    }

    /// The mark before `item`'s label, as [`Ui::list_mark`] draws it, without its badges.
    fn list_mark_alone(
        &mut self,
        item: &ListItem<'_>,
        delegate: &mut impl ListDelegate,
        (x, targeted): (f32, bool),
        rect: Rect,
        opacity: f32,
    ) -> f32 {
        let styles = self.styles();
        let style = styles.list;
        let icon_size = styles.icon.size;
        let slot = Rect::from_min_max(
            Vec2::new(x, rect.min.y),
            Vec2::new(x + icon_size, rect.max.y),
        );
        match item.mark {
            ItemMark::None => return x,
            ItemMark::Preview(icon) => {
                let side = (rect.height() - 2.0 * style.preview_inset).max(icon_size);
                let well = self.pixel_grid().snap_rect(Rect::from_origin_size(
                    Vec2::new(x, rect.center().y - side * 0.5),
                    Vec2::splat(side),
                ));
                if targeted {
                    // The drop's fill around the well, as the row's highlight would be.
                    let around = Rect::from_min_max(
                        Vec2::new(
                            well.min.x - style.preview_inset,
                            rect.min.y + style.highlight_margin_vertical,
                        ),
                        Vec2::new(
                            well.max.x + style.preview_inset,
                            rect.max.y - style.highlight_margin_vertical,
                        ),
                    );
                    self.scene.push_rect(
                        &RectPrimitive::new(around, style.drop_target)
                            .with_corner_radius(style.highlight_radius),
                    );
                }
                self.list_preview(item, delegate, well, icon, opacity);
                return x + side + style.gap;
            }
            ItemMark::Icon(icon) => {
                self.icon(
                    icon_bounds(slot, icon_size),
                    icon,
                    fade(style.label, opacity),
                );
            }
            ItemMark::Tinted(icon, color) => {
                self.icon(icon_bounds(slot, icon_size), icon, fade(color, opacity));
            }
            ItemMark::Color(color) => {
                self.scene.push_rect(
                    &RectPrimitive::new(icon_bounds(slot, style.swatch_size), fade(color, opacity))
                        .with_corner_radius(style.swatch_radius),
                );
            }
        }
        x + icon_size + style.gap
    }

    /// `item`'s preview in `well`: the image `delegate` gives over a checkerboard, else
    /// `icon` in its middle.
    fn list_preview(
        &mut self,
        item: &ListItem<'_>,
        delegate: &mut impl ListDelegate,
        well: Rect,
        icon: koebi_icons::IconId,
        opacity: f32,
    ) {
        let styles = self.styles();
        let style = styles.list;
        let picture = well.inset(style.preview_padding);
        let scale = self.pixel_grid().x.scale;
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a row's preview, in physical pixels"
        )]
        let side = (picture.width() * scale).round().max(0.0) as u32;
        let shown = (side > 0)
            .then(|| delegate.preview(item, Extent::new(side, side)))
            .flatten();
        let Some(shown) = shown else {
            self.icon(
                icon_bounds(well, styles.icon.size),
                icon,
                fade(style.label, opacity),
            );
            return;
        };
        let colors = [style.preview_checker_light, style.preview_checker_dark];
        checkerboard(
            self.scene,
            well,
            style.preview_radius,
            colors.map(|color| fade(color, opacity)),
            style.preview_checker_size,
        );
        let inner = (style.preview_radius - style.preview_padding).max(0.0);
        self.scene.push_image(&ImagePrimitive {
            uv: shown.uv,
            opacity,
            corner_radii: Corners::all(inner),
            ..ImagePrimitive::new(shown.image, picture)
        });
    }
}

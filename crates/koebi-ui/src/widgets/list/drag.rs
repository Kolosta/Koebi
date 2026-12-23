//! Rows on the move: where a single dragged row lands and the gap that opens there, the place
//! it leaves closing behind it, and the pill that carries several rows.
//!
//! - **A single row slides** along the pointer, drawn over the others at the level where it
//!   would land ([`ListDelegate::lands`]). Its own place closes as it leaves it, or stays open
//!   when it stays there too (a link, a copy); a gap a row high opens where it lands, and the
//!   gaps it opened before close. Both move at the pace of folds. Without a place to go, its
//!   own place opens again: that is where it goes back.
//! - **Several rows travel as a pill** below and right of the pointer: an icon for each kind of
//!   row with how many there are ([`ListDelegate::summarize`]), and a line previews where they
//!   go.
//! - **The row the rows go into** is highlighted, as a row is hovered but a step above
//!   (`list-row.drop-target.background`); a sliding row leaves it in sight.
//!
//! [`ListDelegate::lands`]: super::ListDelegate::lands
//! [`ListDelegate::summarize`]: super::ListDelegate::summarize

use core::time::Duration;

use koebi_core::{Color, Rect, Vec2};
use koebi_icons::IconId;
use koebi_render::RectPrimitive;

use super::layout::{decimal, subtree_end};
use super::state::ListState;
use super::{DropPlace, ItemMark, ListDelegate, ListItem, ListStyle, Metrics};
use crate::text::Align;
use crate::ui::Ui;

/// Where a single dragged row shows once dropped, as it slides along the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Landing {
    /// Where it takes its place among the rows: a gap opens there. `None`: no new row shows,
    /// inside a folded row or where it shows already.
    pub at: Option<DropPlace>,
    /// Whether it leaves its own place (a move) or stays there as well (a link, a copy).
    pub leaves: bool,
}

impl Landing {
    /// Moved to `place`: it leaves its own.
    pub const fn moved(place: DropPlace) -> Self {
        Self {
            at: Some(place),
            leaves: true,
        }
    }
}

/// Most kinds of rows a pill counts.
const SUMMARY_PARTS: usize = 4;

/// What the pill carrying several dragged rows shows: an icon for each kind of row, with how
/// many of the rows are of that kind; four kinds at most, in the order they came.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DragSummary {
    parts: [Option<(IconId, usize)>; SUMMARY_PARTS],
}

impl DragSummary {
    /// Counts `count` more rows of the kind `icon` shows; a fifth kind is left out.
    pub fn add(&mut self, icon: IconId, count: usize) {
        if count == 0 {
            return;
        }
        for part in &mut self.parts {
            match part {
                Some((kind, total)) if *kind == icon => {
                    *total += count;
                    return;
                }
                Some(_) => {}
                None => {
                    *part = Some((icon, count));
                    return;
                }
            }
        }
    }

    /// The kinds counted, in the order they came, with their numbers.
    pub fn parts(&self) -> impl Iterator<Item = (IconId, usize)> + '_ {
        self.parts.iter().map_while(|part| *part)
    }

    /// Whether nothing was counted.
    pub fn is_empty(&self) -> bool {
        self.parts[0].is_none()
    }
}

/// Space opening or closing between rows while a row slides, or the place a sliding row
/// leaves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Gap {
    /// The item the space lies before (the number of items: after the last); for the place a
    /// row leaves, the row's own.
    pub(super) before: usize,
    /// Openness when the animation started: 1 is a row's height, or the whole of the rows
    /// that leave.
    from: f32,
    /// Openness now.
    pub(super) current: f32,
    /// Whether it opens, towards 1, or closes.
    opening: bool,
    /// When the animation started: the first frame that lays the list out after the change.
    start: Option<Duration>,
}

impl Gap {
    const fn new(before: usize, current: f32, opening: bool) -> Self {
        Self {
            before,
            from: current,
            current,
            opening,
            start: None,
        }
    }

    /// Whether it is where it goes: wholly open or closed.
    fn settled(&self) -> bool {
        if self.opening {
            self.current >= 1.0
        } else {
            self.current <= 0.0
        }
    }

    /// Opens or closes, from where it is now.
    fn turn(&mut self, opening: bool) {
        if self.opening != opening {
            self.opening = opening;
            self.from = self.current;
            self.start = None;
        }
    }

    /// Advances to `now` at the pace of folds; returns whether it still moves.
    fn advance(&mut self, now: Duration, style: &ListStyle) -> bool {
        let start = *self.start.get_or_insert(now);
        let (to, duration, curve) = if self.opening {
            (1.0, style.expand, &style.expand_curve)
        } else {
            (0.0, style.collapse, &style.collapse_curve)
        };
        let length = duration.as_secs_f32() * (to - self.from).abs();
        let t = if length > 0.0 {
            now.saturating_sub(start).as_secs_f32() / length
        } else {
            1.0
        };
        if t >= 1.0 {
            self.current = to;
            return false;
        }
        self.current = curve
            .ease(t)
            .mul_add(to - self.from, self.from)
            .clamp(0.0, 1.0);
        true
    }
}

/// Most gaps opening or closing at once: past it, the most closed one closes at once.
const MAX_GAPS: usize = 4;

impl ListState {
    /// Advances the gaps and the place a sliding row leaves to `now`, and lets go of the gaps
    /// closed; returns whether something still moves.
    pub(super) fn advance_gaps(&mut self, now: Duration, style: &ListStyle) -> bool {
        let mut moving = self
            .lift
            .as_mut()
            .is_some_and(|lift| lift.advance(now, style));
        for gap in &mut self.gaps {
            moving |= gap.advance(now, style);
        }
        self.gaps.retain(|gap| gap.opening || gap.current > 0.0);
        moving
    }

    /// Opens the gaps before item `index` not opened yet (bit `n` of `placed` for gap `n`):
    /// `y` moves down by their height and the rows below lie as much further from where they
    /// rest (`extra`).
    pub(super) fn place_gaps(
        &self,
        index: usize,
        row_height: f32,
        (mut y, mut extra, mut placed): (f32, f32, u8),
    ) -> (f32, f32, u8) {
        for (bit, gap) in self.gaps.iter().enumerate() {
            if placed & (1 << bit) == 0 && gap.before <= index {
                let space = gap.current * row_height;
                y += space;
                extra += space;
                placed |= 1 << bit;
            }
        }
        (y, extra, placed)
    }

    /// Ends the rows a sliding row lifts, laid out from `top` to `y`: their place shows as
    /// much as it is `open`, and the rows below rest as if it were gone, however open it is,
    /// so that its closing or opening never changes what the pointer points at. Returns where
    /// the next row lies, and how far the rows below lie from where they rest.
    pub(super) fn close_lift(top: f32, y: f32, open: f32, extra: f32) -> (f32, f32) {
        let shown = (y - top) * open;
        (top + shown, extra + shown)
    }

    /// While a single row is dragged: its own place closes when it leaves for `landing`, else
    /// opens again, and a gap opens where it lands, the others closing.
    pub(super) fn slide(&mut self, items: &[ListItem<'_>], landing: Option<Landing>) {
        let Some(&(start, _)) = self.dragged_ranges.first() else {
            return;
        };
        // Rows built again under the drag: the place lifted is another row's now.
        if self.lift.is_some_and(|lift| lift.before != start) {
            self.gaps.clear();
            self.lift = None;
        }
        // Without a place to go, the row goes back: its own place opens again.
        let leaves = landing.is_some_and(|landing| landing.leaves);
        // A landing on a row out of sight (folded, or left out of the items) opens no gap.
        let at = landing
            .and_then(|landing| landing.at)
            .and_then(|place| self.gap_before(items, place));
        self.lift
            .get_or_insert(Gap::new(start, 1.0, true))
            .turn(!leaves);
        for gap in &mut self.gaps {
            gap.turn(Some(gap.before) == at);
        }
        if let Some(before) = at
            && !self.gaps.iter().any(|gap| gap.before == before)
        {
            if self.gaps.len() >= MAX_GAPS
                && let Some(closest) = self
                    .gaps
                    .iter()
                    .enumerate()
                    .filter(|(_, gap)| !gap.opening)
                    .min_by(|a, b| a.1.current.total_cmp(&b.1.current))
                    .map(|(index, _)| index)
            {
                self.gaps.swap_remove(closest);
            }
            self.gaps.push(Gap::new(before, 0.0, true));
        }
        self.drag_depth = landing
            .and_then(|landing| landing.at)
            .and_then(|place| depth_at(items, place))
            .or_else(|| items.get(start).map(|item| item.depth));
    }

    /// Whether the place a sliding row leaves and the gaps still move: each frame then draws
    /// the next. A gap turned this frame starts moving with the next layout.
    pub(super) fn slides(&self) -> bool {
        self.lift.iter().chain(&self.gaps).any(|gap| !gap.settled())
    }

    /// Lets go of the gaps and the lifted place: the drag is over.
    pub(super) fn end_slide(&mut self) {
        self.gaps.clear();
        self.lift = None;
        self.drag_depth = None;
    }

    /// The item before which a row dropped at `place` shows, when the rows show it: none
    /// inside a folded row or one out of sight.
    fn gap_before(&self, items: &[ListItem<'_>], place: DropPlace) -> Option<usize> {
        let (DropPlace::Before(id) | DropPlace::After(id) | DropPlace::Into(id)) = place;
        let row = self.rows.iter().find(|row| row.id == id && !row.leaving)?;
        match place {
            DropPlace::Before(_) => Some(row.item),
            DropPlace::Into(_) if self.folded.contains(&id) => None,
            DropPlace::After(_) | DropPlace::Into(_) => Some(subtree_end(items, row.item)),
        }
    }
}

/// The level a row dropped at `place` takes.
fn depth_at(items: &[ListItem<'_>], place: DropPlace) -> Option<u16> {
    let (DropPlace::Before(id) | DropPlace::After(id) | DropPlace::Into(id)) = place;
    let depth = items.iter().find(|item| item.id == id)?.depth;
    Some(match place {
        DropPlace::Into(_) => depth.saturating_add(1),
        DropPlace::Before(_) | DropPlace::After(_) => depth,
    })
}

impl Ui<'_> {
    /// The single row being dragged, over the others in the list's `viewport`: along the
    /// pointer, held where it was pressed, at the level where it lands, with the number of
    /// rows it carries. It leaves the row it goes into in sight, whose top is at `into`: below
    /// it, or above it at the bottom of the list.
    pub(super) fn list_sliding_row(
        &mut self,
        state: &ListState,
        items: &[ListItem<'_>],
        metrics: Metrics,
        (viewport, into): (Rect, Option<f32>),
    ) {
        let (Some(drag), Some(point)) = (state.drag, self.pointer()) else {
            return;
        };
        if !drag.started || drag.cancelled || state.lift.is_none() {
            return;
        }
        let Some(&(start, end)) = state.dragged_ranges.first() else {
            return;
        };
        let Some(item) = items.get(start) else {
            return;
        };
        let styles = self.styles();
        let style = styles.list;
        let height = metrics.row_height;
        let lowest = (viewport.max.y - height).max(viewport.min.y);
        let mut top = (point.y - drag.grab).clamp(viewport.min.y, lowest);
        if let Some(into) = into
            && top < into + height
            && top + height > into
        {
            top = if into + height <= lowest {
                into + height
            } else {
                into - height
            };
        }
        let rect = Rect::from_min_max(
            Vec2::new(viewport.min.x, top),
            Vec2::new(viewport.max.x, top + height),
        );
        let margin = Vec2::new(
            style.highlight_margin_horizontal,
            style.highlight_margin_vertical,
        );
        self.scene.push_rect(
            &RectPrimitive::new(
                Rect::from_min_max(rect.min + margin, rect.max - margin),
                style.drag_background,
            )
            .with_corner_radius(style.highlight_radius),
        );
        let depth = state.drag_depth.unwrap_or(item.depth);
        let mut x = metrics.start + f32::from(depth) * metrics.indent + metrics.indent;
        x = self.list_mark(item.mark, x, rect, 1.0);
        let mut digits = [0; 20];
        let carried = end - start - 1;
        let count = (carried > 0).then(|| decimal(carried, &mut digits));
        let count_width = count.map_or(0.0, |count| self.text_width(count, &styles.text.detail));
        let end_x = rect.max.x - style.padding;
        let room = (end_x - x - count.map_or(0.0, |_| count_width + style.gap)).max(0.0);
        let drawn = self.label(
            item.label,
            Rect::from_min_max(Vec2::new(x, rect.min.y), Vec2::new(x + room, rect.max.y)),
            &styles.text.label,
            style.label,
            Align::Start,
        );
        if let Some(count) = count {
            let at = x + drawn + style.gap;
            self.label(
                count,
                Rect::from_min_max(
                    Vec2::new(at, rect.min.y),
                    Vec2::new(at + count_width, rect.max.y),
                ),
                &styles.text.detail,
                style.count,
                Align::Start,
            );
        }
    }

    /// The pill carrying several dragged rows below and right of the pointer (the drop preview
    /// stays in sight): an icon for each kind of row with how many there are, as `delegate`
    /// counts them, else by the rows' icons; without icons, the first row's label and the
    /// number of rows.
    pub(super) fn list_pill(
        &mut self,
        state: &ListState,
        items: &[ListItem<'_>],
        delegate: &mut impl ListDelegate,
        metrics: Metrics,
    ) {
        if !state.is_dragging() || state.dragged.len() < 2 {
            return;
        }
        let (Some(point), Some(&(first, _))) = (self.pointer(), state.dragged_ranges.first())
        else {
            return;
        };
        let mut summary = DragSummary::default();
        delegate.summarize(&state.dragged, &mut summary);
        if summary.is_empty() {
            // The dragged rows' items, where their ranges start.
            for &(index, _) in &state.dragged_ranges {
                if let Some(ItemMark::Icon(icon) | ItemMark::Tinted(icon, _)) =
                    items.get(index).map(|item| item.mark)
                {
                    summary.add(icon, 1);
                }
            }
        }
        let styles = self.styles();
        let style = styles.list;
        let icon_size = styles.icon.size;
        let at = Vec2::new(point.x + style.indent, point.y + metrics.row_height * 0.5);
        let mut digits = [0; 20];
        if summary.is_empty() {
            let Some(label) = items.get(first).map(|item| item.label) else {
                return;
            };
            let count = decimal(state.dragged.len(), &mut digits);
            let label_width = self
                .text_width(label, &styles.text.label)
                .min(metrics.row_height * 12.0);
            let count_width = self.text_width(count, &styles.text.detail);
            let pill =
                self.list_pill_background(at, label_width + style.gap + count_width, metrics);
            let text = Rect::from_min_max(
                Vec2::new(pill.min.x + style.padding, pill.min.y),
                Vec2::new(pill.min.x + style.padding + label_width, pill.max.y),
            );
            let ink = fade(style.label, style.drag_opacity);
            self.label(label, text, &styles.text.label, ink, Align::Start);
            let rect = Rect::from_min_max(
                Vec2::new(text.max.x + style.gap, pill.min.y),
                Vec2::new(pill.max.x - style.padding, pill.max.y),
            );
            let ink = fade(style.count, style.drag_opacity);
            self.label(count, rect, &styles.text.detail, ink, Align::Start);
            return;
        }
        // Each kind: its icon, its number, a gap before the next.
        let width = summary
            .parts()
            .map(|(_, count)| {
                icon_size
                    + style.gap
                    + self.text_width(decimal(count, &mut digits), &styles.text.detail)
            })
            .sum::<f32>()
            + style.gap * (summary.parts().count() - 1) as f32;
        let pill = self.list_pill_background(at, width, metrics);
        let mut x = pill.min.x + style.padding;
        for (icon, count) in summary.parts() {
            let slot = Rect::from_min_max(
                Vec2::new(x, pill.min.y),
                Vec2::new(x + icon_size, pill.max.y),
            );
            self.icon(
                crate::icon::icon_bounds(slot, icon_size),
                icon,
                fade(style.label, style.drag_opacity),
            );
            x += icon_size + style.gap;
            let count = decimal(count, &mut digits);
            let count_width = self.text_width(count, &styles.text.detail);
            self.label(
                count,
                Rect::from_min_max(
                    Vec2::new(x, pill.min.y),
                    Vec2::new(x + count_width, pill.max.y),
                ),
                &styles.text.detail,
                fade(style.count, style.drag_opacity),
                Align::Start,
            );
            x += count_width + style.gap;
        }
    }

    /// The pill's background from `at`, holding `content` wide: returns its rectangle.
    fn list_pill_background(&mut self, at: Vec2, content: f32, metrics: Metrics) -> Rect {
        let style = self.styles().list;
        let pill = Rect::from_origin_size(
            at,
            Vec2::new(content + 2.0 * style.padding, metrics.row_height),
        );
        self.scene.push_rect(
            &RectPrimitive::new(pill, fade(style.drag_background, style.drag_opacity))
                .with_corner_radius(metrics.row_height * 0.5),
        );
        pill
    }
}

/// `color` at `opacity` of its alpha.
fn fade(color: Color, opacity: f32) -> Color {
    color.with_alpha(color.a * opacity)
}

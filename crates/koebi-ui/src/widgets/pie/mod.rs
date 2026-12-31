//! Pie menus: up to eight items around a center, chosen by the direction the pointer takes from
//! it or by a click.
//!
//! - **Opening** ([`PieState::open`]): about a point, the pointer usually, by a shortcut whose
//!   key is still down. Released once the pointer points at an item, the key chooses it;
//!   released before, the pie stays open for a click.
//! - **Slots:** items take them in this order ([`SLOTS`]): left, right, bottom, top, top
//!   left, top right, bottom left, bottom right. Items that would leave the window move the
//!   whole pie inside it.
//! - **Pointing:** over an item, that item; elsewhere past `pie.dead-zone` from the center, the
//!   item of the slot nearest the pointer's direction.
//! - **Choosing:** a click, [`PIE_CHOOSE`] or the held key released choose the item pointed at,
//!   when it is enabled. A click in the center, the right button and [`PIE_CLOSE`] close the pie
//!   without choosing. While the pie is open, its keys apply wherever the pointer is and the
//!   pointer's buttons reach nothing else.
//! - **Drawn above everything:** a ring about the center, marked towards the pointer
//!   (`pie.ring.*`, `pie.indicator.color`), and the items in pills that look like menu items
//!   (`menu.*`), the one pointed at highlighted.

use core::f32::consts::FRAC_1_SQRT_2;

use koebi_core::input::Key;
use koebi_core::{Color, Rect, Vec2};
use koebi_icons::IconId;
use koebi_input::{ActionDef, ActionGroup, ActionKind, Context, Hint, ModifierRule, Shortcut};
use koebi_render::RectPrimitive;
use koebi_tokens::component;

use crate::id::WidgetId;
use crate::routing::Layer;
use crate::text::Align;
use crate::ui::Ui;
use koebi_design::Resolve;

/// An open pie: its keys apply wherever the pointer is.
pub const PIE: Context = Context::new("pie");

/// Closes the pie without choosing.
pub static PIE_CLOSE: ActionDef = ActionDef {
    id: "pie.close",
    label: "Close pie menu",
    description: "Closes the open pie menu without choosing anything.",
    context: PIE,
    defaults: &[Shortcut::key(Key::Escape).modifiers(ModifierRule::ANY)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Confirm, 2)),
};

/// Chooses the item the pointer points at.
pub static PIE_CHOOSE: ActionDef = ActionDef {
    id: "pie.choose",
    label: "Choose in pie menu",
    description: "Chooses the item of the open pie menu the pointer points at.",
    context: PIE,
    defaults: &[
        Shortcut::key(Key::Enter).modifiers(ModifierRule::ANY),
        Shortcut::key(Key::KeypadEnter).modifiers(ModifierRule::ANY),
    ],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Confirm, 1)),
};

/// The actions of pie menus, for the keymap.
pub static PIE_ACTIONS: ActionGroup = ActionGroup {
    name: "Pie menus",
    actions: &[&PIE_CLOSE, &PIE_CHOOSE],
};

/// The directions items lie in from the center, in the order they take them: left, right,
/// bottom, top, top left, top right, bottom left, bottom right (y down).
pub const SLOTS: [Vec2; 8] = [
    Vec2::new(-1.0, 0.0),
    Vec2::new(1.0, 0.0),
    Vec2::new(0.0, 1.0),
    Vec2::new(0.0, -1.0),
    Vec2::new(-FRAC_1_SQRT_2, -FRAC_1_SQRT_2),
    Vec2::new(FRAC_1_SQRT_2, -FRAC_1_SQRT_2),
    Vec2::new(-FRAC_1_SQRT_2, FRAC_1_SQRT_2),
    Vec2::new(FRAC_1_SQRT_2, FRAC_1_SQRT_2),
];

/// The widget key of the region over the window that takes the pointer's buttons.
const OUTSIDE: u64 = u64::MAX;

/// An item of a pie: its label, its icon, whether it can be chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PieItem<'a> {
    /// What it says.
    pub label: &'a str,
    /// Its icon, before the label.
    pub icon: Option<IconId>,
    /// Whether it can be chosen; a disabled item is drawn dimmed.
    pub enabled: bool,
}

impl<'a> PieItem<'a> {
    /// An enabled item without an icon.
    pub const fn new(label: &'a str) -> Self {
        Self {
            label,
            icon: None,
            enabled: true,
        }
    }

    /// The item with `icon`.
    #[must_use]
    pub const fn icon(mut self, icon: IconId) -> Self {
        self.icon = Some(icon);
        self
    }

    /// The item, enabled or not.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// How pies look, from the `pie.*` tokens; their items take the menus' style.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PieStyle {
    /// Distance from the center to where the items lie.
    pub radius: f32,
    /// Radius of the center, where the pointer points at no direction.
    pub dead_zone: f32,
    /// The ring about the center.
    pub ring: Color,
    /// Its width.
    pub ring_width: f32,
    /// The mark on the ring towards the pointer.
    pub indicator: Color,
}

impl PieStyle {
    /// Reads the style from `tokens`.
    pub fn resolve(tokens: &impl Resolve) -> Self {
        use component as c;
        Self {
            radius: tokens.get(c::PIE_RADIUS),
            dead_zone: tokens.get(c::PIE_DEAD_ZONE),
            ring: tokens.get(c::PIE_RING_COLOR),
            ring_width: tokens.get(c::PIE_RING_WIDTH),
            indicator: tokens.get(c::PIE_INDICATOR_COLOR),
        }
    }
}

/// Whether a pie is open, about what, and the item it points at. Keep one per pie, between
/// frames.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PieState {
    /// The center asked for, in the local units of the space the pie is shown from, while
    /// open.
    anchor: Option<Vec2>,
    /// The key of the shortcut that opened it, until it is released.
    held: Option<Key>,
    /// The item pointed at on the last frame.
    pointed: Option<usize>,
}

impl PieState {
    /// A closed pie.
    pub const fn new() -> Self {
        Self {
            anchor: None,
            held: None,
            pointed: None,
        }
    }

    /// Opens the pie about `center`, in the local units of the space it is shown from. `held`
    /// is the key of the shortcut that opened it, if it is down: releasing it chooses the item
    /// pointed at.
    pub fn open(&mut self, center: Vec2, held: Option<Key>) {
        *self = Self {
            anchor: Some(center),
            held,
            pointed: None,
        };
    }

    /// Closes the pie.
    pub fn close(&mut self) {
        *self = Self::new();
    }

    /// Whether the pie is open.
    pub const fn is_open(&self) -> bool {
        self.anchor.is_some()
    }

    /// The item the pointer pointed at on the last frame.
    pub const fn pointed(&self) -> Option<usize> {
        self.pointed
    }
}

/// The rectangle of an item of `size` in `slot` of a pie about `center`: beside the point at
/// `radius` in the slot's direction, away from the center, and centered on it vertically
/// (horizontally too above and below the center).
fn item_rect(center: Vec2, slot: Vec2, radius: f32, size: Vec2) -> Rect {
    let anchor = center + slot * radius;
    let x = if slot.x < -0.1 {
        anchor.x - size.x
    } else if slot.x > 0.1 {
        anchor.x
    } else {
        anchor.x - size.x * 0.5
    };
    Rect::from_origin_size(Vec2::new(x, anchor.y - size.y * 0.5), size)
}

/// How far `rect` must move to lie inside `bounds` (as far as it fits).
fn inside(rect: Rect, bounds: Rect) -> Vec2 {
    let axis = |low: f32, high: f32, min: f32, max: f32| {
        if low < min {
            min - low
        } else if high > max {
            (max - high).max(min - low)
        } else {
            0.0
        }
    };
    Vec2::new(
        axis(rect.min.x, rect.max.x, bounds.min.x, bounds.max.x),
        axis(rect.min.y, rect.max.y, bounds.min.y, bounds.max.y),
    )
}

/// The item `pointer` points at: the one under it, else the one of the slot nearest its
/// direction from `center` past `dead_zone`.
fn pointed_at(pointer: Vec2, center: Vec2, rects: &[Rect], dead_zone: f32) -> Option<usize> {
    if let Some(under) = rects.iter().position(|rect| rect.contains(pointer)) {
        return Some(under);
    }
    let offset = pointer - center;
    let distance = offset.length();
    if distance <= dead_zone {
        return None;
    }
    let direction = offset * (1.0 / distance);
    (0..rects.len()).max_by(|&a, &b| SLOTS[a].dot(direction).total_cmp(&SLOTS[b].dot(direction)))
}

impl Ui<'_> {
    /// Shows the pie of `state` with `items` when it is open, above everything, kept inside
    /// `bounds` (the window, in its logical pixels), and returns the index of the item chosen
    /// this frame. Items past the eighth are left out.
    ///
    /// Releasing the key that opened it, once the pointer points at an item, chooses that
    /// item; a click or [`PIE_CHOOSE`] choose the item pointed at, a click in the center, the
    /// right button or [`PIE_CLOSE`] close the pie. A disabled item cannot be chosen.
    pub fn pie(
        &mut self,
        id: WidgetId,
        state: &mut PieState,
        items: &[PieItem<'_>],
        bounds: Rect,
    ) -> Option<usize> {
        let anchor = state.anchor?;
        let space = self.window_space();
        if !space.is_valid() || items.is_empty() {
            state.close();
            return None;
        }
        self.grab(PIE);
        let styles = self.styles();
        let (style, menu, font) = (styles.pie, &styles.menu, &styles.text.label);
        let count = items.len().min(SLOTS.len());

        // The items about the center, the whole pie moved inside the bounds.
        let mut rects = [Rect::ZERO; SLOTS.len()];
        let mut center = space.map_point(anchor);
        for (index, item) in items.iter().take(count).enumerate() {
            let icon = item.icon.map_or(0.0, |_| menu.icon_size + menu.icon_gap);
            let width = self.text_width(item.label, font) + icon + menu.item_padding * 2.0;
            let size = Vec2::new(width.ceil(), menu.item_height);
            rects[index] = item_rect(center, SLOTS[index], style.radius, size);
        }
        let ring = Rect::from_center_size(center, Vec2::splat(style.dead_zone * 2.0));
        let extent = rects[..count]
            .iter()
            .fold(ring, |extent, rect| extent.union(rect));
        let shift = inside(extent, bounds);
        center += shift;
        for rect in &mut rects[..count] {
            *rect = rect.translate(shift);
        }

        let pointer = self.window_pointer();
        state.pointed = pointer
            .and_then(|pointer| pointed_at(pointer, center, &rects[..count], style.dead_zone));
        let choosable = state.pointed.filter(|&index| items[index].enabled);
        if self.triggered(&PIE_CLOSE) {
            state.close();
            return None;
        }
        let mut chosen = None;
        if self.triggered(&PIE_CHOOSE) {
            chosen = choosable;
        }
        if let Some(key) = state.held
            && !self.input().keys_held().any(|held| held == key)
        {
            // Released: pointing at an item chooses it; else the pie waits for a click.
            state.held = None;
            chosen = chosen.or(choosable);
        }

        let mut close = false;
        self.on_layer(Layer::FLOATING, |ui| {
            // The pointer's buttons reach nothing but the pie while it is open.
            let response = ui.interact(id.with(OUTSIDE), bounds);
            if response.secondary_pressed {
                close = true;
                return;
            }
            if response.clicked {
                match state.pointed {
                    None => close = true,
                    Some(_) => chosen = chosen.or(choosable),
                }
            }
            ui.draw_pie(state, items, &rects[..count], center, pointer);
        });
        if close {
            state.close();
            return None;
        }
        if chosen.is_some() {
            state.close();
        }
        chosen
    }

    /// Draws the ring about `center`, marked towards `pointer`, and the items in `rects`.
    fn draw_pie(
        &mut self,
        state: &PieState,
        items: &[PieItem<'_>],
        rects: &[Rect],
        center: Vec2,
        pointer: Option<Vec2>,
    ) {
        let styles = self.styles();
        let (style, menu, font) = (styles.pie, &styles.menu, &styles.text.label);
        // The ring, outlined so that it shows on any background.
        let outer = style.dead_zone + style.ring_width * 0.5;
        let scene = self.scene();
        for (radius, width, color) in [
            (
                outer + menu.border_width,
                style.ring_width + menu.border_width * 2.0,
                menu.border_color,
            ),
            (outer, style.ring_width, style.ring),
        ] {
            scene.push_rect(
                &RectPrimitive::new(
                    Rect::from_center_size(center, Vec2::splat(radius * 2.0)),
                    Color::TRANSPARENT,
                )
                .with_corner_radius(radius)
                .with_border(width, color),
            );
        }
        if let Some(pointer) = pointer {
            let offset = pointer - center;
            let distance = offset.length();
            if distance > style.dead_zone {
                let mark = center + offset * (style.dead_zone / distance);
                scene.push_rect(
                    &RectPrimitive::new(
                        Rect::from_center_size(mark, Vec2::splat(style.ring_width * 2.0)),
                        style.indicator,
                    )
                    .with_corner_radius(style.ring_width),
                );
            }
        }
        for (index, (item, &rect)) in items.iter().zip(rects).enumerate() {
            let lit = item.enabled && state.pointed == Some(index);
            let background = if lit {
                menu.item_selected
            } else {
                menu.background
            };
            self.scene().push_rect(
                &RectPrimitive::new(rect, background)
                    .with_corner_radius(rect.height() * 0.5)
                    .with_border(menu.border_width, menu.border_color),
            );
            let color = match (item.enabled, lit) {
                (false, _) => menu.label_disabled,
                (true, true) => menu.label_selected,
                (true, false) => menu.label,
            };
            let mut text = Rect::from_min_max(
                Vec2::new(rect.min.x + menu.item_padding, rect.min.y),
                Vec2::new(rect.max.x - menu.item_padding, rect.max.y),
            );
            if let Some(icon) = item.icon {
                let square = Rect::from_origin_size(
                    Vec2::new(text.min.x, rect.center().y - menu.icon_size * 0.5),
                    Vec2::splat(menu.icon_size),
                );
                let tint = if item.enabled { menu.icon_color } else { color };
                self.icon(square, icon, if lit { color } else { tint });
                text.min.x += menu.icon_size + menu.icon_gap;
            }
            self.label(item.label, text, font, color, Align::Start);
        }
    }
}

#[cfg(test)]
mod tests;

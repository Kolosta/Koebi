//! The wrapped cursor of drags ([ADR 0032]).
//!
//! A pan, a modal transform or a drag of handles must not stop at the edge of the editor that
//! runs it. While it lasts:
//!
//! - the system's pointer is locked ([`Ui::lock_pointer`]) and reports motion only, at the
//!   system's speed;
//! - the motion moves a [`VirtualCursor`], without bounds, in the editor's units: what the
//!   operation follows, so that guides keep pointing past the edges;
//! - the cursor drawn is the virtual one folded into the editor's rect ([`fold`]): it leaves by
//!   one edge and comes back by the other;
//! - when the drag ends, the pointer is released where the drawn cursor is: one warp, no drift.
//!
//! The drawn cursor is a glyph of the icon set ([`Ui::cursor_glyph`]): move, pan, rotate
//! (turned along the motion) or scale (along the guide), at the size and in the colors of the
//! `icon.cursor.*` tokens, outlined so that it shows on any canvas.
//!
//! [ADR 0032]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0032-editing-across-editors.md

use koebi_core::{Rect, Vec2};
use koebi_design::Resolve;
use koebi_icons::{IconId, cursors};
use koebi_tokens::component;

use crate::icon::{IconInk, IconPaint, paint_icon};
use crate::routing::Layer;
use crate::ui::Ui;

/// `point` folded into `rect`: what lies past an edge comes back by the opposite one, as many
/// times as it went past. A rect without area gives its corner.
pub fn fold(point: Vec2, rect: Rect) -> Vec2 {
    let size = rect.size();
    let axis = |value: f32, min: f32, length: f32| {
        if length > 0.0 {
            min + (value - min).rem_euclid(length)
        } else {
            min
        }
    };
    Vec2::new(
        axis(point.x, rect.min.x, size.x),
        axis(point.y, rect.min.y, size.y),
    )
}

/// The cursor a wrapped drag follows: moved by the pointer's motion, without bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VirtualCursor {
    position: Vec2,
}

impl VirtualCursor {
    /// A cursor at `at`, where the drag started (local units).
    pub const fn new(at: Vec2) -> Self {
        Self { position: at }
    }

    /// Where it is, past the edges included: what the drag follows.
    pub const fn position(self) -> Vec2 {
        self.position
    }

    /// Moves it by `motion`.
    pub fn advance(&mut self, motion: Vec2) {
        self.position += motion;
    }

    /// Where it is drawn: its position folded into `rect`.
    pub fn folded(self, rect: Rect) -> Vec2 {
        fold(self.position, rect)
    }
}

/// A glyph standing for the pointer during a wrapped drag.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CursorGlyph {
    /// Four arrows: a move or a pan.
    Move,
    /// A curved double arrow, turned along the circle around `pivot`: a rotation.
    Rotate {
        /// The center of the rotation (local units).
        pivot: Vec2,
    },
    /// A double arrow along the line from `pivot`: a scale.
    Scale {
        /// The center of the scale (local units).
        pivot: Vec2,
    },
}

impl CursorGlyph {
    /// Its icon, and how far it turns clockwise (radians) for a drag whose cursor is at
    /// `cursor`, past the edges included: rotations and scales turn with the line from their
    /// pivot, as the guide drawn along it.
    pub fn icon(self, cursor: Vec2) -> (IconId, f32) {
        let along = |pivot: Vec2| {
            let line = cursor - pivot;
            if line == Vec2::ZERO {
                0.0
            } else {
                line.y.atan2(line.x)
            }
        };
        match self {
            Self::Move => (cursors::MOVE_ALL_DIRECTIONS, 0.0),
            // At rest, the arc lies over the top: tangent to a circle around a pivot below.
            Self::Rotate { pivot } => {
                (cursors::ROTATE, along(pivot) + core::f32::consts::FRAC_PI_2)
            }
            Self::Scale { pivot } => (cursors::MOVE_LEFT_RIGHT, along(pivot)),
        }
    }
}

/// How operation cursors look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CursorStyle {
    /// The side of a cursor glyph, in logical pixels.
    pub size: f32,
    /// Its color.
    pub color: koebi_core::Color,
    /// The color of the outline that keeps it visible on light and dark canvases.
    pub outline: koebi_core::Color,
}

impl CursorStyle {
    /// Reads the style from `tokens`.
    pub fn resolve(tokens: &impl Resolve) -> Self {
        Self {
            size: tokens.get(component::ICON_CURSOR_SIZE),
            color: tokens.get(component::ICON_CURSOR_COLOR),
            outline: tokens.get(component::ICON_CURSOR_OUTLINE),
        }
    }
}

impl Ui<'_> {
    /// Keeps a wrapped drag going this frame: the pointer stays locked, `cursor` moves by the
    /// pointer's motion of the frame, and the pointer will come back where `cursor` is drawn
    /// in `rect` when frames stop asking. Returns the motion (local units).
    pub fn wrap_pointer(&mut self, cursor: &mut VirtualCursor, rect: Rect) -> Vec2 {
        let motion = self.pointer_delta();
        cursor.advance(motion);
        self.lock_pointer(cursor.folded(rect));
        motion
    }

    /// Draws `glyph` for the pointer of a wrapped drag whose cursor is `cursor`: where the
    /// cursor is drawn in `rect`, above everything, turned along its pivot's line.
    pub fn cursor_glyph(&mut self, glyph: CursorGlyph, cursor: VirtualCursor, rect: Rect) {
        let (icon, angle) = glyph.icon(cursor.position());
        let style = self.styles().cursor;
        let center = self.window_point(cursor.folded(rect));
        let half = Vec2::splat(style.size / 2.0);
        let glyph = Rect::from_min_max(center - half, center + half);
        self.on_layer(Layer::OVERLAY, |ui| {
            let scene = ui.scene();
            // The outline: the glyph moved a pixel each way around it, then the glyph.
            let outline = IconPaint::Ink(IconInk::uniform(style.outline));
            for dx in [-1.0, 0.0, 1.0] {
                for dy in [-1.0, 0.0, 1.0] {
                    if dx != 0.0 || dy != 0.0 {
                        let moved = glyph.translate(Vec2::new(dx, dy));
                        paint_icon(scene, moved, icon, outline, angle);
                    }
                }
            }
            paint_icon(
                scene,
                glyph,
                icon,
                IconPaint::Ink(IconInk::uniform(style.color)),
                angle,
            );
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect() -> Rect {
        Rect::from_min_max(Vec2::new(10.0, 20.0), Vec2::new(110.0, 70.0))
    }

    #[test]
    fn points_inside_stay_where_they_are() {
        for point in [
            Vec2::new(10.0, 20.0),
            Vec2::new(60.0, 45.0),
            Vec2::new(109.5, 69.5),
        ] {
            assert_eq!(fold(point, rect()), point);
        }
    }

    #[test]
    fn points_past_an_edge_come_back_by_the_other() {
        // 5 past the right edge: 5 from the left one; 12 above the top: 12 from the bottom.
        assert_eq!(fold(Vec2::new(115.0, 8.0), rect()), Vec2::new(15.0, 58.0));
        // Past several times, either way.
        assert_eq!(
            fold(Vec2::new(-245.0, 220.0), rect()),
            Vec2::new(55.0, 20.0)
        );
        // The far edges belong to the near ones.
        assert_eq!(fold(Vec2::new(110.0, 70.0), rect()), Vec2::new(10.0, 20.0));
        // No area: the corner.
        let line = Rect::from_min_max(Vec2::new(3.0, 4.0), Vec2::new(3.0, 9.0));
        assert_eq!(fold(Vec2::new(50.0, 6.0), line), Vec2::new(3.0, 6.0));
    }

    #[test]
    fn rotations_and_scales_turn_with_the_line_from_their_pivot() {
        use core::f32::consts::{FRAC_PI_2, PI};
        let pivot = Vec2::new(50.0, 50.0);
        let near = |(icon, angle): (IconId, f32), want: (IconId, f32)| {
            assert_eq!(icon, want.0);
            assert!((angle - want.1).abs() < 1e-6, "{angle} {}", want.1);
        };
        near(
            CursorGlyph::Move.icon(Vec2::new(90.0, 10.0)),
            (cursors::MOVE_ALL_DIRECTIONS, 0.0),
        );
        // Above the pivot, the arc rests as drawn; to its right, it stands, a quarter turn.
        let rotate = CursorGlyph::Rotate { pivot };
        near(rotate.icon(Vec2::new(50.0, 0.0)), (cursors::ROTATE, 0.0));
        near(
            rotate.icon(Vec2::new(90.0, 50.0)),
            (cursors::ROTATE, FRAC_PI_2),
        );
        near(rotate.icon(Vec2::new(50.0, 90.0)), (cursors::ROTATE, PI));
        // A scale's arrows lie along the line: flat to the right, upright below.
        let scale = CursorGlyph::Scale { pivot };
        near(
            scale.icon(Vec2::new(80.0, 50.0)),
            (cursors::MOVE_LEFT_RIGHT, 0.0),
        );
        near(
            scale.icon(Vec2::new(50.0, 80.0)),
            (cursors::MOVE_LEFT_RIGHT, FRAC_PI_2),
        );
        // On the pivot itself, nothing to turn along.
        near(scale.icon(pivot), (cursors::MOVE_LEFT_RIGHT, 0.0));
    }

    #[test]
    fn the_cursor_follows_every_motion_without_drift() {
        let mut cursor = VirtualCursor::new(Vec2::new(100.0, 60.0));
        // A long drag to the right and back, in uneven steps.
        let steps = [7.25, 13.5, 40.0, 3.125, 90.0];
        for step in steps {
            cursor.advance(Vec2::new(step, 0.0));
        }
        let gone: f32 = steps.iter().sum();
        assert_eq!(cursor.position(), Vec2::new(100.0 + gone, 60.0));
        assert_eq!(
            cursor.folded(rect()).x,
            10.0 + (90.0 + gone).rem_euclid(100.0)
        );
        for step in steps {
            cursor.advance(Vec2::new(-step, 0.0));
        }
        assert_eq!(cursor.position(), Vec2::new(100.0, 60.0));
        assert_eq!(cursor.folded(rect()), Vec2::new(100.0, 60.0));
    }
}

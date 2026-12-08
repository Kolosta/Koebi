//! The 2D cursor ([ADR 0032]): where objects are added, a pivot point and an orientation.
//!
//! The session's edit context holds it ([`Cursor`]): its position, its rotation, and whether it
//! was placed. It rests unseen at the origin until it is placed; every Viewport then draws it,
//! the same in each.
//!
//! - **Drawn** as a ring of eight arcs, alternately white and red (`viewport.cursor.ring`,
//!   `viewport.cursor.ring-accent`), crossed by four ticks along its axes: the positive x and y
//!   ticks in the axes' colors, the others in `viewport.cursor.tick`; the ring is outlined in
//!   the ticks' color and the ticks in the ring's, so that both show on any page.
//! - **Placed** ([`Placing`]) by a press of the 2D Cursor tool or Shift+right button under any
//!   tool: it follows the pointer until the button is released, snapped as the session says
//!   ([`Snapper::snap_point`]), the magnet inverted by Ctrl.
//! - **Turned** ([`Turning`]) by R with the 2D Cursor tool: it follows the pointer's direction
//!   about the cursor, by increments with the magnet; confirmed, it stays, cancelled, it comes
//!   back.
//! - **Moved** by the snap pie (Shift+S): to the selection, the active object, the origins, the
//!   grid.
//!
//! The cursor is not part of the document: placing and turning it are not undo steps.
//!
//! [ADR 0032]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0032-editing-across-editors.md

use std::sync::Arc;

use core::f32::consts::TAU;
use core::f64::consts::{FRAC_PI_2, TAU as TAU_64};

use koebi_core::{Color, Vec2};
use koebi_design::DesignSystem;
use koebi_doc::Session;
use koebi_doc::eval::Program;
use koebi_doc::session::Cursor;
use koebi_geom::Point;
use koebi_render::{LinePrimitive, Scene};
use koebi_tokens::component;
use koebi_ui::VirtualCursor;

use crate::snap::{self, SnapStyle, SnapView, Snapper};

/// Arcs of the ring, alternately in the ring's color and the accent.
const ARCS: usize = 8;

/// Straight segments drawing each arc.
const SEGMENTS: usize = 4;

/// How the 2D cursor looks, from the `viewport.cursor.*` tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CursorStyle {
    /// The ring's color, and the ticks' outline.
    pub(crate) ring: Color,
    /// The ring's other color.
    pub(crate) accent: Color,
    /// The negative ticks.
    pub(crate) tick: Color,
    /// The positive x and y ticks.
    pub(crate) axes: [Color; 2],
    /// The ring's radius.
    pub(crate) radius: f32,
    /// The ring's and the ticks' width.
    pub(crate) width: f32,
}

impl CursorStyle {
    /// Reads the style from `design`.
    pub(crate) fn resolve(design: &DesignSystem) -> Self {
        Self {
            ring: design.get(component::VIEWPORT_CURSOR_RING),
            accent: design.get(component::VIEWPORT_CURSOR_RING_ACCENT),
            tick: design.get(component::VIEWPORT_CURSOR_TICK),
            axes: [
                design.get(component::VIEWPORT_CURSOR_AXIS_X),
                design.get(component::VIEWPORT_CURSOR_AXIS_Y),
            ],
            radius: design.get(component::VIEWPORT_CURSOR_RADIUS),
            width: design.get(component::VIEWPORT_CURSOR_WIDTH),
        }
    }
}

/// The screen direction of `angle` (radians, from x toward y, y down as on the screen).
fn direction(angle: f64) -> Vec2 {
    #[allow(clippy::cast_possible_truncation, reason = "a direction on the screen")]
    let (sin, cos) = (angle.sin() as f32, angle.cos() as f32);
    Vec2::new(cos, sin)
}

/// Draws `cursor` at `center` (the canvas's point of its position), once placed.
pub(crate) fn draw(scene: &mut Scene, style: CursorStyle, cursor: &Cursor, center: Vec2) {
    if !cursor.placed {
        return;
    }
    let radius = style.radius;
    #[allow(clippy::cast_precision_loss, reason = "a few dozen segments")]
    let point = |step: usize| {
        let angle = TAU * step as f32 / (ARCS * SEGMENTS) as f32;
        center + Vec2::new(angle.cos(), angle.sin()) * radius
    };
    // The ring's outline, in the ticks' color, so that its white arcs show on a white page.
    for step in 0..ARCS * SEGMENTS {
        scene.push_line(&LinePrimitive::new(
            point(step),
            point(step + 1),
            style.width + 2.0,
            style.tick,
        ));
    }
    for arc in 0..ARCS {
        let color = if arc % 2 == 0 {
            style.ring
        } else {
            style.accent
        };
        for segment in 0..SEGMENTS {
            let step = arc * SEGMENTS + segment;
            scene.push_line(&LinePrimitive::new(
                point(step),
                point(step + 1),
                style.width,
                color,
            ));
        }
    }
    // The ticks cross the ring along the cursor's axes, outlined in the ring's color.
    let x = direction(cursor.rotation);
    let y = direction(cursor.rotation + FRAC_PI_2);
    for (along, color) in [
        (x, style.axes[0]),
        (y, style.axes[1]),
        (-x, style.tick),
        (-y, style.tick),
    ] {
        let from = center + along * (radius * 0.4);
        let to = center + along * (radius * 1.7);
        let outline = style.width * 0.5 + 1.0;
        scene.push_line(&LinePrimitive::new(
            from - along,
            to + along,
            style.width + outline,
            style.ring,
        ));
        scene.push_line(&LinePrimitive::new(from, to, style.width * 0.75, color));
    }
}

/// Places the 2D cursor at `position`, shown from now on.
pub(crate) fn place(session: &mut Session, position: Point) {
    let cursor = &mut session.context_mut().cursor;
    cursor.position = position;
    cursor.placed = true;
}

/// A placement of the 2D cursor in progress: it follows the pointer, snapped, until the button
/// is released.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Placing {
    /// What it snaps to: the whole drawing, nothing moving.
    snapper: Box<Snapper>,
}

impl Placing {
    /// A placement over what `pages` draw.
    pub(crate) fn new(pages: &[Arc<Program>]) -> Self {
        Self {
            snapper: Box::new(Snapper::new(pages, &|_| false)),
        }
    }

    /// Places the cursor at `point`, snapped as the session says with the magnet inverted when
    /// `invert`, finer when `precise`.
    pub(crate) fn follow(
        &mut self,
        session: &mut Session,
        point: Point,
        view: SnapView,
        invert: bool,
        precise: bool,
    ) {
        let settings = session.context().snapping;
        let point = if settings.enabled == invert {
            self.snapper.unmark();
            point
        } else {
            self.snapper.snap_point(&settings, point, view, precise)
        };
        place(session, point);
    }

    /// Draws the target engaged and the candidates near the cursor.
    pub(crate) fn draw(
        &self,
        scene: &mut Scene,
        style: SnapStyle,
        to_screen: &dyn Fn(Point) -> Vec2,
    ) {
        self.snapper.draw(scene, style, to_screen);
    }
}

/// A turn of the 2D cursor in progress: it follows the pointer's direction about the cursor,
/// from where the pointer was when it began.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Turning {
    /// The rotation when it began, which a cancel puts back.
    from: f64,
    /// The pointer, wrapped in the canvas.
    cursor: VirtualCursor,
    /// Where the pointer was when it began.
    start: Vec2,
    /// The pointer's turn about the cursor so far, unwrapped past half turns.
    angle: f64,
    /// The pointer's direction change on the last frame, wrapped.
    last: f64,
}

impl Turning {
    /// A turn of the session's cursor, the pointer at `pointer`.
    pub(crate) fn new(session: &Session, pointer: Vec2) -> Self {
        Self {
            from: session.context().cursor.rotation,
            cursor: VirtualCursor::new(pointer),
            start: pointer,
            angle: 0.0,
            last: 0.0,
        }
    }

    /// The pointer it follows.
    pub(crate) fn cursor(&mut self) -> &mut VirtualCursor {
        &mut self.cursor
    }

    /// The pointer as drawn.
    pub(crate) const fn pointer(&self) -> VirtualCursor {
        self.cursor
    }

    /// Turns the cursor, at `center` on the screen, as the pointer turned about it; by the
    /// session's rotation increments (finer when `precise`) when `snapped`.
    pub(crate) fn follow(
        &mut self,
        session: &mut Session,
        center: Vec2,
        snapped: bool,
        precise: bool,
    ) {
        let direction = |point: Vec2| {
            let line = point - center;
            f64::from(line.y).atan2(f64::from(line.x))
        };
        let current = direction(self.cursor.position()) - direction(self.start);
        let mut step = current - self.last;
        step -= TAU_64 * (step / TAU_64).round();
        self.angle += step;
        self.last = current;
        let settings = session.context().snapping;
        let mut turn = self.angle;
        if snapped {
            let increment = if precise {
                settings.rotate_precision
            } else {
                settings.rotate_increment
            };
            turn = snap::increment(turn.to_degrees(), increment).to_radians();
        }
        session.context_mut().cursor.rotation = self.from + turn;
    }

    /// Puts the rotation back as it was.
    pub(crate) fn cancel(&self, session: &mut Session) {
        session.context_mut().cursor.rotation = self.from;
    }
}

#[cfg(test)]
mod tests {
    use koebi_doc::ops;

    use super::*;

    fn session() -> Session {
        Session::new(ops::new_document().unwrap().0)
    }

    #[test]
    fn placing_shows_the_cursor_where_the_snapped_pointer_is() {
        let mut session = session();
        assert!(!session.context().cursor.placed);
        let view = SnapView {
            reach: 2.0,
            grid: None,
        };
        let mut placing = Placing::new(&[]);
        // The magnet off: where the pointer is.
        placing.follow(&mut session, Point::new(12.3, 45.6), view, false, false);
        let cursor = session.context().cursor;
        assert_eq!(
            (cursor.position, cursor.placed),
            (Point::new(12.3, 45.6), true)
        );
        // Inverted by Ctrl: on increments of 10, or of 1 under Shift.
        placing.follow(&mut session, Point::new(12.3, 45.6), view, true, false);
        assert_eq!(session.context().cursor.position, Point::new(10.0, 50.0));
        placing.follow(&mut session, Point::new(12.3, 45.6), view, true, true);
        assert_eq!(session.context().cursor.position, Point::new(12.0, 46.0));
    }

    #[test]
    fn turning_follows_the_pointer_about_the_cursor_and_cancels_back() {
        let mut session = session();
        session.context_mut().cursor.rotation = 0.25;
        let center = Vec2::new(100.0, 100.0);
        let mut turning = Turning::new(&session, Vec2::new(150.0, 100.0));
        // A quarter turn of the pointer, past which it keeps going.
        *turning.cursor() = VirtualCursor::new(Vec2::new(100.0, 150.0));
        turning.follow(&mut session, center, false, false);
        let rotation = session.context().cursor.rotation;
        assert!((rotation - (0.25 + FRAC_PI_2)).abs() < 1e-6, "{rotation}");
        *turning.cursor() = VirtualCursor::new(Vec2::new(50.0, 99.0));
        turning.follow(&mut session, center, false, false);
        *turning.cursor() = VirtualCursor::new(Vec2::new(100.0, 40.0));
        turning.follow(&mut session, center, false, false);
        let rotation = session.context().cursor.rotation;
        assert!(
            (rotation - (0.25 + 3.0 * FRAC_PI_2)).abs() < 1e-6,
            "{rotation}"
        );
        // By increments of 5°.
        *turning.cursor() =
            VirtualCursor::new(Vec2::new(100.0 + 50.0 * 0.999, 100.0 + 50.0 * 0.05));
        turning.follow(&mut session, center, true, false);
        let degrees = (session.context().cursor.rotation - 0.25).to_degrees();
        assert!((degrees - 365.0).abs() < 1e-6, "{degrees}");
        turning.cancel(&mut session);
        assert_eq!(session.context().cursor.rotation, 0.25);
    }
}

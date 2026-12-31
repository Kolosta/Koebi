//! Navigating a canvas in units of its own, the Viewport's document and the Node Graph's graph:
//! a [`Camera`] over an area of the editor, and what moves it ([`Navigation`]).
//!
//! - **Camera:** the point at the middle of the area and a zoom, logical pixels per unit, in
//!   f64: screen and canvas map exactly at every zoom.
//! - **Navigation**, each through its editor's own actions ([`Actions`]), so that each editor
//!   keeps its shortcuts: the middle button drags the canvas, the pointer wrapped in the area
//!   (ADR 0032) so that the pan never stops at an edge, a tenth as fast under Shift and by steps
//!   of the grid under Ctrl, once pressed during the drag; the wheel and a pinch zoom around the
//!   pointer, keys around the middle; steps pan; two fingers on a touch screen drag and spread
//!   the canvas. Notches of the wheel a component under the pointer takes (a number field with
//!   Ctrl) leave the canvas alone.
//! - **Framings** move the camera in an eased motion ([`Navigation::move_to`]), the zoom
//!   evenly in its logarithm.

use std::time::Duration;

use koebi_core::input::Key;
use koebi_core::{Rect, Vec2};
use koebi_design::value::CubicBezier;
use koebi_geom::{Point, Vector};
use koebi_input::ActionDef;
use koebi_render::DotGrid;
use koebi_ui::{Amount, PointerButton, Ui, VirtualCursor};

use super::pointer::Follow;

/// The point of the canvas at the middle of the area, and logical pixels per canvas unit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Camera {
    /// The canvas point at the middle of the area.
    pub(crate) center: Point,
    /// Logical pixels per canvas unit.
    pub(crate) zoom: f64,
}

/// The smallest and the largest zoom of a canvas.
pub(crate) type ZoomRange = (f64, f64);

impl Camera {
    /// The screen point, in f64, of canvas point `point` with this camera over `area`.
    pub(crate) fn screen_wide(self, area: Rect, point: Point) -> [f64; 2] {
        let at = wide(area.center()) + (point - self.center) * self.zoom;
        [at.x, at.y]
    }

    /// The screen point of canvas point `point` with this camera over `area`, held to a few
    /// million pixels around it: drawing clips it.
    pub(crate) fn screen(self, area: Rect, point: Point) -> Vec2 {
        let [x, y] = self.screen_wide(area, point);
        #[allow(
            clippy::cast_possible_truncation,
            reason = "clamped to what f32 holds exactly enough for a clipped edge"
        )]
        Vec2::new(x.clamp(-1e7, 1e7) as f32, y.clamp(-1e7, 1e7) as f32)
    }

    /// The canvas point under screen point `point`.
    pub(crate) fn document(self, area: Rect, point: Vec2) -> Point {
        self.center + (wide(point) - wide(area.center())) * (1.0 / self.zoom)
    }

    /// Zooms by `factor` within `range`, keeping the canvas point under `anchor` (a screen
    /// point) in place. A factor that is not positive and finite does nothing.
    pub(crate) fn zoom_at(&mut self, area: Rect, anchor: Vec2, factor: f64, range: ZoomRange) {
        if !(factor.is_finite() && factor > 0.0) {
            return;
        }
        let held = self.document(area, anchor);
        self.zoom = (self.zoom * factor).clamp(range.0, range.1);
        self.center = held - (wide(anchor) - wide(area.center())) * (1.0 / self.zoom);
    }

    /// Moves the view by `delta` logical pixels on screen: the canvas moves the other way.
    pub(crate) fn pan(&mut self, delta: Vector) {
        self.center += delta * (1.0 / self.zoom);
    }

    /// The camera showing `bounds` (canvas units) in `area` with a margin, its zoom within
    /// `range`; `None` for bounds without width or height.
    pub(crate) fn fitted(area: Rect, bounds: koebi_geom::Rect, range: ZoomRange) -> Option<Self> {
        let fit = (f64::from(area.width()) / bounds.width())
            .min(f64::from(area.height()) / bounds.height())
            * 0.9;
        (fit.is_finite() && fit > 0.0).then(|| Self {
            center: bounds.center(),
            zoom: fit.clamp(range.0, range.1),
        })
    }
}

/// `point` in f64.
pub(crate) fn wide(point: Vec2) -> Vector {
    Vector::new(f64::from(point.x), f64::from(point.y))
}

/// An editor's navigation actions: each editor has its own, which its context holds.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Actions {
    /// Drags the canvas while the button or key that started it stays down.
    pub(crate) pan: &'static ActionDef,
    pub(crate) zoom_in: &'static ActionDef,
    pub(crate) zoom_out: &'static ActionDef,
    pub(crate) pan_left: &'static ActionDef,
    pub(crate) pan_right: &'static ActionDef,
    pub(crate) pan_up: &'static ActionDef,
    pub(crate) pan_down: &'static ActionDef,
}

/// How far each action moves the camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Steps {
    /// The zoom factor of one notch of the wheel or one key press, above 1.
    pub(crate) zoom: f64,
    /// The logical pixels one step of a pan moves.
    pub(crate) pan: f64,
    /// The spacing of the grid shown ([`grid_spacing`]), in canvas units, which a drag under
    /// Ctrl moves by; `None` without a grid.
    pub(crate) grid: Option<f64>,
    /// The zoom's limits.
    pub(crate) range: ZoomRange,
}

/// The spacing of the grid's dots shown at `zoom`, in canvas units: the finer level's once it
/// shows more than half.
pub(crate) fn grid_spacing(dots: &DotGrid, zoom: f64) -> Option<f64> {
    dots.levels(zoom).map(|levels| {
        if levels.fine > 0.5 {
            levels.spacing / f64::from(dots.subdivisions)
        } else {
            levels.spacing
        }
    })
}

/// What holds the canvas while it is dragged: the buttons down and the key held when the drag
/// started, and the pointer it follows, wrapped in the canvas (ADR 0032): the pan never stops
/// at an edge.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Grip {
    pointer: Follow,
    /// How far the canvas went since the drag started, in logical pixels.
    panned: Vector,
    /// Whether Ctrl is held since the drag started, as Shift may be ([`Follow`]): it means
    /// nothing until it is pressed again.
    is_ctrl_held_from_start: bool,
    buttons: [bool; 3],
    key: Option<Key>,
}

impl Grip {
    /// Follows this frame's motion of the pointer, wrapped in `area`; how far the canvas goes
    /// with it, in logical pixels, by whole steps of `grid` pixels under Ctrl.
    fn follow(&mut self, ui: &mut Ui<'_>, area: Rect, grid: Option<f64>) -> Vector {
        self.pointer.follow(ui, area);
        let ctrl = ui.input().modifiers().ctrl();
        self.is_ctrl_held_from_start &= ctrl;
        let mut to = wide(self.pointer.moved());
        if ctrl
            && !self.is_ctrl_held_from_start
            && let Some(step) = grid
        {
            to = Vector::new((to.x / step).round(), (to.y / step).round()) * step;
        }
        let motion = to - self.panned;
        self.panned = to;
        motion
    }
}

const BUTTONS: [PointerButton; 3] = [
    PointerButton::Primary,
    PointerButton::Secondary,
    PointerButton::Middle,
];

/// A camera moving to another, eased.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Motion {
    from: Camera,
    to: Camera,
    /// When it started, on the interface's clock.
    start: Duration,
}

/// What moves a camera: the drag holding it, and an eased framing in progress.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Navigation {
    grip: Option<Grip>,
    motion: Option<Motion>,
}

impl Navigation {
    /// The cursor the drag in progress follows, where the pointer it locks is drawn.
    pub(crate) fn grip(&self) -> Option<VirtualCursor> {
        self.grip.map(|grip| grip.pointer.cursor())
    }

    /// Whether a framing moves the camera.
    #[cfg(test)]
    pub(crate) const fn is_moving(&self) -> bool {
        self.motion.is_some()
    }

    /// Stops the framing in progress where it is.
    pub(crate) const fn stop(&mut self) {
        self.motion = None;
    }

    /// Starts an eased move of the camera from `from` to `to` at `now`.
    pub(crate) const fn move_to(&mut self, from: Camera, to: Camera, now: Duration) {
        self.motion = Some(Motion {
            from,
            to,
            start: now,
        });
    }

    /// Advances the framing in progress to `now`, over `duration` along `easing`; whether it
    /// goes on.
    pub(crate) fn advance(
        &mut self,
        camera: &mut Camera,
        now: Duration,
        duration: Duration,
        easing: &CubicBezier,
    ) -> bool {
        let Some(motion) = self.motion else {
            return false;
        };
        let elapsed = now.saturating_sub(motion.start);
        if duration.is_zero() || elapsed >= duration {
            *camera = motion.to;
            self.motion = None;
            return false;
        }
        #[allow(clippy::cast_possible_truncation, reason = "a share from 0 to 1")]
        let t = (elapsed.as_secs_f64() / duration.as_secs_f64()) as f32;
        let eased = f64::from(easing.ease(t));
        // The zoom moves evenly in its logarithm: each step looks the same.
        let (from, to) = (motion.from.zoom.ln(), motion.to.zoom.ln());
        camera.zoom = (from + (to - from) * eased).exp();
        camera.center = motion.from.center + (motion.to.center - motion.from.center) * eased;
        true
    }

    /// Moves `camera` over `area` from the drag holding it, the touches and `actions`, by
    /// `steps`; the points `is_covered` tells are not the canvas's, what lies over it. Returns
    /// the pointer when it lies free on the canvas, for the editor's own actions.
    pub(crate) fn navigate(
        &mut self,
        ui: &mut Ui<'_>,
        camera: &mut Camera,
        (area, is_covered): (Rect, impl Fn(Vec2) -> bool),
        actions: &Actions,
        steps: Steps,
    ) -> Option<Vec2> {
        let input = ui.input();
        // A drag holds the canvas while a button or the key that started it stays down.
        if let Some(mut grip) = self.grip {
            let held = BUTTONS
                .iter()
                .zip(grip.buttons)
                .any(|(button, down)| down && input.is_button_down(*button))
                || grip
                    .key
                    .is_some_and(|key| input.keys_held().any(|held| held == key));
            if held {
                let grid = steps.grid.map(|spacing| spacing * camera.zoom);
                camera.pan(-grip.follow(ui, area, grid));
                self.grip = Some(grip);
            } else {
                self.grip = None;
            }
        }
        // Two fingers or more on the canvas: it follows their middle and their spread.
        if ui.input().touch_count() >= 2
            && let Some(middle) = ui
                .touch_middle()
                .filter(|middle| area.contains(*middle) && !is_covered(*middle))
        {
            let moved = ui.touch_moved();
            let spread = f64::from(ui.input().touch_spread());
            if moved != Vec2::ZERO || (spread - 1.0).abs() > f64::EPSILON {
                self.motion = None;
                camera.pan(-wide(moved));
                camera.zoom_at(area, middle, spread, steps.range);
            }
        }
        // During another action, or over what covers the canvas, these gestures are not the
        // canvas's.
        let point = ui
            .pointer()
            .filter(|point| ui.pointer_is_free() && area.contains(*point) && !is_covered(*point))?;
        if self.grip.is_none() && ui.triggered(actions.pan) {
            self.motion = None;
            let input = ui.input();
            let buttons = BUTTONS.map(|button| input.is_button_down(button));
            let modifiers = input.modifiers();
            self.grip = Some(Grip {
                pointer: Follow::holding(point, modifiers.shift()),
                panned: Vector::ZERO,
                is_ctrl_held_from_start: modifiers.ctrl(),
                buttons,
                // A key starts the drag only when no button is down.
                key: if buttons.contains(&true) {
                    None
                } else {
                    input.keys_held().last()
                },
            });
            ui.hold_pointer();
        }
        // Notches a component under the pointer takes (a number field with Ctrl) are its own.
        let is_wheel_taken = ui.is_wheel_claimed();
        let is_for_canvas =
            |amount: &Amount| !is_wheel_taken || !matches!(amount, Amount::Notches(_));
        for (action, inward) in [(actions.zoom_in, true), (actions.zoom_out, false)] {
            for amount in ui.amounts(action).filter(is_for_canvas) {
                self.motion = None;
                // From a key, on the middle of the view; from the wheel or a pinch, the pointer.
                let anchor = if amount == Amount::Once {
                    area.center()
                } else {
                    point
                };
                let factor = zoom_factor(amount, steps.zoom, inward);
                camera.zoom_at(area, anchor, factor, steps.range);
            }
        }
        for (action, direction) in [
            (actions.pan_left, Vector::new(-1.0, 0.0)),
            (actions.pan_right, Vector::new(1.0, 0.0)),
            (actions.pan_up, Vector::new(0.0, -1.0)),
            (actions.pan_down, Vector::new(0.0, 1.0)),
        ] {
            for amount in ui.amounts(action).filter(is_for_canvas) {
                self.motion = None;
                camera.pan(direction * pan_length(amount, steps.pan));
            }
        }
        Some(point)
    }
}

/// The zoom factor of one trigger of Zoom In (`inward`) or Zoom Out.
fn zoom_factor(amount: Amount, step: f64, inward: bool) -> f64 {
    let notches = match amount {
        // A pinch zooms by its own scale, whichever way.
        Amount::Scale(scale) => return f64::from(scale),
        Amount::Once => 1.0,
        Amount::Notches(notches) => f64::from(notches),
    };
    step.powf(if inward { notches } else { -notches })
}

/// The logical pixels one trigger of a pan moves.
fn pan_length(amount: Amount, step: f64) -> f64 {
    match amount {
        Amount::Notches(notches) => f64::from(notches) * step,
        Amount::Once | Amount::Scale(_) => step,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RANGE: ZoomRange = (1e-9, 1e12);

    fn area() -> Rect {
        Rect::from_min_max(Vec2::new(10.0, 20.0), Vec2::new(410.0, 320.0))
    }

    fn assert_near(actual: f64, expected: f64, tolerance: f64) {
        assert!(
            (actual - expected).abs() <= tolerance,
            "{actual} is not {expected}"
        );
    }

    #[test]
    fn zooming_keeps_the_point_under_the_pointer() {
        let mut camera = Camera {
            center: Point::new(3.0, -2.0),
            zoom: 1.5,
        };
        let anchor = Vec2::new(150.0, 80.0);
        let before = camera.document(area(), anchor);
        camera.zoom_at(area(), anchor, 2.0, RANGE);
        assert_near(camera.zoom, 3.0, 1e-12);
        assert!((camera.document(area(), anchor) - before).length() < 1e-9);
        // Deep in, the point stays as exactly.
        for _ in 0..200 {
            camera.zoom_at(area(), anchor, 1.15, RANGE);
        }
        assert!((camera.document(area(), anchor) - before).length() < 1e-9);
        // The zoom stays within its limits, and factors that are not one do nothing.
        camera.zoom_at(area(), anchor, 1e40, RANGE);
        assert_near(camera.zoom, RANGE.1, 1.0);
        camera.zoom_at(area(), anchor, f64::NAN, RANGE);
        camera.zoom_at(area(), anchor, -1.0, RANGE);
        assert_near(camera.zoom, RANGE.1, 1.0);
    }

    #[test]
    fn fitting_frames_bounds_in_the_area() {
        let bounds = koebi_geom::Rect::new(Point::new(-50.0, 0.0), Point::new(150.0, 100.0));
        let fitted = Camera::fitted(area(), bounds, RANGE).expect("a camera");
        assert_eq!(fitted.center, bounds.center());
        let (min, max) = (
            fitted.screen_wide(area(), bounds.min),
            fitted.screen_wide(area(), bounds.max),
        );
        // A tenth of the area left as a margin, on the side that limits.
        assert_near(max[0] - min[0], 360.0, 1e-9);
        assert!(max[1] - min[1] <= f64::from(area().height()));
        // Within the range.
        assert_eq!(
            Camera::fitted(area(), bounds, (4.0, 8.0)).unwrap().zoom,
            4.0
        );
        let empty = koebi_geom::Rect::new(Point::ORIGIN, Point::ORIGIN);
        assert_eq!(Camera::fitted(area(), empty, RANGE), None);
    }

    #[test]
    fn a_framing_move_eases_to_its_camera() {
        let mut navigation = Navigation::default();
        let from = Camera {
            center: Point::ORIGIN,
            zoom: 1.0,
        };
        let to = Camera {
            center: Point::new(100.0, 50.0),
            zoom: 4.0,
        };
        let easing = CubicBezier {
            x1: 0.4,
            y1: 0.0,
            x2: 0.2,
            y2: 1.0,
        };
        let second = Duration::from_secs(1);
        let mut camera = from;
        navigation.move_to(from, to, Duration::ZERO);
        assert!(navigation.is_moving());
        assert!(navigation.advance(&mut camera, Duration::from_millis(500), second, &easing));
        assert!(camera.zoom > 1.0 && camera.zoom < 4.0);
        assert!(!navigation.advance(&mut camera, second, second, &easing));
        assert_eq!(camera, to);
        assert!(!navigation.is_moving());
        // Stopped, it stays where it is.
        navigation.move_to(to, from, Duration::ZERO);
        navigation.stop();
        assert!(!navigation.advance(&mut camera, second, second, &easing));
        assert_eq!(camera, to);
    }
}

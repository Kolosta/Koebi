//! The pointer a gesture follows across frames: wrapped in its canvas, so that it never stops at an
//! edge (#299), and slowed to a tenth under Shift for precision. A Viewport's modal transforms
//! ([`super::viewport`]), the Node Graph's moves ([`super::node_graph`]) and the pan of both
//! canvases ([`super::navigation`]) follow it alike.

use koebi_core::{Rect, Vec2};
use koebi_ui::{Ui, VirtualCursor};

/// The pointer a gesture follows: where it began, the cursor drawn, wrapped in the canvas, and
/// the motion that counts since, slowed under Shift.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Follow {
    /// Where the pointer was when it began (local units).
    start: Vec2,
    /// The cursor drawn, wrapped in the canvas.
    cursor: VirtualCursor,
    /// The motion that counts since it began.
    effective: Vec2,
    /// Whether a frame ran it already: the motion of the frame it starts in came before it.
    is_running: bool,
    /// Whether Shift is held since it began, as the key that began it may ask (Shift+D): it
    /// means nothing more until it is pressed again.
    is_shift_held_from_start: bool,
    /// Whether Shift is held for precision.
    is_precise: bool,
}

impl Follow {
    /// The pointer followed from `at`.
    pub(crate) fn new(at: Vec2) -> Self {
        Self {
            start: at,
            cursor: VirtualCursor::new(at),
            effective: Vec2::ZERO,
            is_running: false,
            is_shift_held_from_start: true,
            is_precise: false,
        }
    }

    /// The pointer of a drag pressed at `from`, followed from `at`, where it went far enough to
    /// drag: what it did since the press counts, so that what the press grabbed stays under it.
    pub(crate) fn dragged(from: Vec2, at: Vec2) -> Self {
        Self {
            start: from,
            cursor: VirtualCursor::new(at),
            effective: at - from,
            is_running: true,
            is_shift_held_from_start: true,
            is_precise: false,
        }
    }

    /// The pointer of a drag that holds the canvas from `at`, followed from the next frame on;
    /// `is_shift_held` tells whether Shift is held as it begins.
    pub(crate) fn holding(at: Vec2, is_shift_held: bool) -> Self {
        Self {
            start: at,
            cursor: VirtualCursor::new(at),
            effective: Vec2::ZERO,
            is_running: true,
            is_shift_held_from_start: is_shift_held,
            is_precise: false,
        }
    }

    /// Follows this frame's motion of the pointer, wrapped in the canvas `area`, a tenth of it
    /// under Shift ([`Self::is_precise`]); holds the pointer.
    pub(crate) fn follow(&mut self, ui: &mut Ui<'_>, area: Rect) {
        let motion = ui.wrap_pointer(&mut self.cursor, area);
        let shift = ui.input().modifiers().shift();
        self.is_shift_held_from_start &= shift;
        self.is_precise = shift && !self.is_shift_held_from_start;
        if self.is_running {
            let slow = if self.is_precise { 0.1 } else { 1.0 };
            self.effective += motion * slow;
        } else {
            // The pointer was where the transform starts: what it did before does not count.
            self.cursor = VirtualCursor::new(self.start);
            self.is_running = true;
        }
        ui.hold_pointer();
    }

    /// Where the pointer began.
    pub(crate) const fn start(&self) -> Vec2 {
        self.start
    }

    /// Where the motion that counts brings it.
    pub(crate) fn now(&self) -> Vec2 {
        self.start + self.effective
    }

    /// The motion that counts since it began.
    pub(crate) const fn moved(&self) -> Vec2 {
        self.effective
    }

    /// Whether no motion counts yet: the pointer is where it began.
    pub(crate) fn is_still(&self) -> bool {
        self.effective == Vec2::ZERO
    }

    /// The cursor drawn.
    pub(crate) const fn cursor(&self) -> VirtualCursor {
        self.cursor
    }

    /// Whether Shift asks for precision this frame.
    pub(crate) const fn is_precise(&self) -> bool {
        self.is_precise
    }

    /// Whether a frame followed it already.
    pub(crate) const fn is_running(&self) -> bool {
        self.is_running
    }
}

//! Blocks reordered by dragging their grip, as Blender's modifier panels are: blocks stacked
//! down a column (panels, cards), each with a grip the caller draws ([`ReorderState::grip`]).
//!
//! - **Pressing a grip lifts its block**, which follows the pointer up and down the column,
//!   drawn over the others (the caller draws it last, at [`ReorderState::lifted_top`]).
//! - **The others slide out of its way** at the pace of folds (`panel.expand.*` and
//!   `panel.collapse.*`): those between its place and where it would land move by its room, the
//!   block's height and the gap after it, opening a gap there. Where it lands is where its middle
//!   falls among the others' middles.
//! - **A block may be held to some places** ([`ReorderState::grip_among`]): it follows the
//!   pointer and lands within them only, blocks of another kind lying before or after.
//! - **Releasing the grip** gives the move once ([`Reorder`]), where it landed differs from its
//!   place: the caller moves the block there, and the blocks lie at rest at once. A grip let go
//!   otherwise (its block no longer drawn, the column showing something else:
//!   [`ReorderState::let_go`]) moves nothing.
//!
//! The state keeps where each block lay on the last frame, so that it allocates nothing once
//! it has met as many blocks as the column holds.

use core::ops::Range;
use core::time::Duration;

use crate::input::Input;
use crate::ui::{Response, Ui};
use crate::widgets::parts::Tween;

/// A block moved by its grip: from its place to where it landed, both counted among the blocks
/// in their order before the move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reorder {
    /// Its place.
    pub from: usize,
    /// Where it goes: its place among the others once moved.
    pub to: usize,
}

/// The block lifted by its grip.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Lifted {
    /// Its place in the column.
    from: usize,
    /// Where it would land.
    to: usize,
    /// Its top when the grip was pressed.
    top: f32,
    /// How far the pointer moved since.
    moved: f32,
    /// Its height.
    height: f32,
    /// The places it may land at: the first and the last.
    among: (usize, usize),
}

/// The blocks of one column on the move: which one is lifted, how far the others slide, and
/// where each lay on the last frame. Keep one per column.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReorderState {
    lifted: Option<Lifted>,
    /// How far each block slides: its share of the lifted block's room, from -1 (up) to 1.
    slides: Vec<Tween>,
    /// Where each block lay, at rest: its top and its height.
    laid: Vec<(f32, f32)>,
    /// The space between two blocks.
    gap: f32,
}

impl ReorderState {
    /// Nothing lifted.
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a frame of a column of `count` blocks `gap` apart, `input` the frame's. A block
    /// lifted past the count (the column shrank), or while the pointer's button is up and was
    /// not released this frame (its grip was not drawn when it came up), is let go.
    pub fn begin(&mut self, input: &Input, count: usize, gap: f32) {
        self.gap = gap;
        if self.slides.len() < count {
            self.slides.resize(count, Tween::new(0.0));
            self.laid.resize(count, (0.0, 0.0));
        }
        self.slides.truncate(count);
        self.laid.truncate(count);
        let is_held = input.is_down() || input.released();
        if self
            .lifted
            .is_some_and(|lifted| lifted.from >= count || !is_held)
        {
            self.let_go();
        }
    }

    /// The place of the block lifted, if any.
    pub fn lifted(&self) -> Option<usize> {
        self.lifted.map(|lifted| lifted.from)
    }

    /// The height of the block lifted, as it was when its grip was pressed: the room its place
    /// keeps in the column while it is away.
    pub fn lifted_height(&self) -> Option<f32> {
        self.lifted.map(|lifted| lifted.height)
    }

    /// Lets the lifted block go without moving it, every block at rest: the column shows
    /// another list.
    pub fn let_go(&mut self) {
        self.lifted = None;
        for slide in &mut self.slides {
            slide.set(0.0);
        }
    }

    /// Where the lifted block's top lies, following the pointer, within the places it may land
    /// at: from the first one's top to where its bottom meets the last one's.
    pub fn lifted_top(&self) -> Option<f32> {
        let lifted = self.lifted?;
        let (first, last) = lifted.among;
        let first = self.laid.get(first).map_or(lifted.top, |&(top, _)| top);
        let last = self
            .laid
            .get(last)
            .map_or(lifted.top, |&(top, height)| top + height - lifted.height);
        Some((lifted.top + lifted.moved).clamp(first, last.max(first)))
    }

    /// Where to draw the block at `place`, whose place in the column has its top at `top`:
    /// slid out of the lifted block's way. `None` for the lifted block itself, drawn last at
    /// [`Self::lifted_top`], and for a place past the count [`Self::begin`] was given. Records
    /// `top` for the next frame; give the block's height drawn to [`Self::laid`].
    pub fn place(&mut self, ui: &mut Ui<'_>, place: usize, top: f32) -> Option<f32> {
        if let Some(laid) = self.laid.get_mut(place) {
            laid.0 = top;
        }
        if self.lifted() == Some(place) {
            return None;
        }
        let target = self.target(place);
        let room = self.lifted.map_or(0.0, |lifted| lifted.height + self.gap);
        let style = &ui.styles().collapsible_panel;
        let (duration, curve) = if target == 0.0 {
            style.collapse
        } else {
            style.expand
        };
        let now = ui.input().time();
        let slide = self.slides.get_mut(place)?;
        if slide.advance(target, now, duration, &curve) {
            // At the pace of folds, which ask for their next frame so.
            ui.request_redraw_after(Duration::from_millis(16));
        }
        Some(top + slide.value() * room)
    }

    /// Records the height of the block at `place`, as drawn this frame.
    pub fn laid(&mut self, place: usize, height: f32) {
        if let Some(laid) = self.laid.get_mut(place) {
            laid.1 = height;
        }
    }

    /// How far the block at `place` slides, as a share of the lifted block's room: up into the
    /// place it leaves, or down out of the place it takes.
    fn target(&self, place: usize) -> f32 {
        let Some(lifted) = self.lifted else {
            return 0.0;
        };
        if lifted.from < place && place <= lifted.to {
            -1.0
        } else if lifted.to <= place && place < lifted.from {
            1.0
        } else {
            0.0
        }
    }

    /// Takes the grip of the block at `place`, `response` its interaction this frame: a press
    /// lifts the block, holding it follows the pointer, and the release gives where it lands
    /// when it is not its own place.
    pub fn grip(&mut self, place: usize, response: Response) -> Option<Reorder> {
        self.grip_among(place, response, 0..self.laid.len())
    }

    /// The same, the block landing among the places of `among` only (which holds its own): a
    /// block of a kind the column keeps together.
    pub fn grip_among(
        &mut self,
        place: usize,
        response: Response,
        among: Range<usize>,
    ) -> Option<Reorder> {
        if response.pressed && self.lifted.is_none() {
            let (top, height) = self.laid.get(place).copied()?;
            let last = among.end.min(self.laid.len()).saturating_sub(1);
            self.lifted = Some(Lifted {
                from: place,
                to: place,
                top,
                moved: 0.0,
                height,
                among: (among.start.min(place), last.max(place)),
            });
        }
        let lifted = self.lifted.filter(|lifted| lifted.from == place)?;
        if response.held {
            let moved = response.drag_delta.y;
            let to = self.landing(lifted, moved);
            self.lifted = Some(Lifted {
                to,
                moved,
                ..lifted
            });
            return None;
        }
        // Let go: the blocks lie at rest in their new order at once. Only a release moves it.
        self.let_go();
        (response.released && lifted.to != lifted.from).then_some(Reorder {
            from: lifted.from,
            to: lifted.to,
        })
    }

    /// Where `lifted`, moved by `moved`, would land: how many other blocks have their middle
    /// above its own, within the places it may land at.
    fn landing(&self, lifted: Lifted, moved: f32) -> usize {
        let middle = lifted.top + moved + lifted.height * 0.5;
        let above = self
            .laid
            .iter()
            .enumerate()
            .filter(|&(place, &(top, height))| place != lifted.from && top + height * 0.5 < middle)
            .count();
        above.clamp(lifted.among.0, lifted.among.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use koebi_core::Vec2;

    /// The input of a frame with the pointer's button down.
    fn button_down() -> Input {
        let mut input = Input::new();
        input.primary_button(true, Vec2::ZERO);
        input
    }

    /// A column of three blocks 30 high, 4 apart, laid out at rest.
    fn column() -> ReorderState {
        let mut state = ReorderState::new();
        state.begin(&button_down(), 3, 4.0);
        for place in 0..3 {
            state.laid[place] = (place as f32 * 34.0, 30.0);
        }
        state
    }

    fn held(moved: f32) -> Response {
        Response {
            held: true,
            drag_delta: Vec2::new(0.0, moved),
            ..Response::default()
        }
    }

    #[test]
    fn a_lifted_block_lands_where_its_middle_falls() {
        let mut state = column();
        let press = Response {
            pressed: true,
            ..held(0.0)
        };
        assert_eq!(state.grip(0, press), None);
        assert_eq!(state.lifted(), Some(0));
        // Its middle at 15: still first. Past the second's middle (49): second.
        assert_eq!(state.grip(0, held(20.0)), None);
        assert_eq!(state.lifted.map(|lifted| lifted.to), Some(0));
        assert_eq!(state.grip(0, held(40.0)), None);
        assert_eq!(state.lifted.map(|lifted| lifted.to), Some(1));
        // The second slides up into its place, the third stays.
        assert!((state.target(1) + 1.0).abs() < f32::EPSILON);
        assert!(state.target(2).abs() < f32::EPSILON);
        // Past the third's middle (83): last.
        assert_eq!(state.grip(0, held(80.0)), None);
        assert_eq!(state.lifted_top(), Some(68.0));
        let released = Response {
            released: true,
            ..Response::default()
        };
        assert_eq!(state.grip(0, released), Some(Reorder { from: 0, to: 2 }));
        assert_eq!(state.lifted(), None);
    }

    #[test]
    fn a_block_put_back_in_its_place_moves_nothing() {
        let mut state = column();
        let press = Response {
            pressed: true,
            ..held(0.0)
        };
        state.grip(2, press);
        state.grip(2, held(-40.0));
        assert_eq!(state.lifted.map(|lifted| lifted.to), Some(1));
        // The second slides down out of its way.
        assert!((state.target(1) - 1.0).abs() < f32::EPSILON);
        state.grip(2, held(-5.0));
        assert_eq!(state.grip(2, Response::default()), None);
        // Another block's grip does nothing while one is lifted.
        state.grip(2, press);
        assert_eq!(state.grip(0, press), None);
        assert_eq!(state.lifted(), Some(2));
        // The column shrinking past it lets it go.
        state.begin(&button_down(), 2, 4.0);
        assert_eq!(state.lifted(), None);
        // So does a frame whose button is up and was not released: its grip was not drawn.
        state.grip(1, press);
        assert_eq!(state.lifted(), Some(1));
        state.begin(&button_down(), 2, 4.0);
        assert_eq!(state.lifted(), Some(1));
        state.begin(&Input::new(), 2, 4.0);
        assert_eq!(state.lifted(), None);
    }

    #[test]
    fn a_block_held_to_some_places_lands_among_them_only() {
        let mut state = column();
        let press = Response {
            pressed: true,
            ..held(0.0)
        };
        // The second and the third kept together: the third goes no higher than the second.
        state.grip_among(2, press, 1..3);
        state.grip_among(2, held(-80.0), 1..3);
        assert_eq!(state.lifted.map(|lifted| lifted.to), Some(1));
        assert_eq!(state.lifted_top(), Some(34.0));
        assert!(state.target(0).abs() < f32::EPSILON);
        let released = Response {
            released: true,
            ..Response::default()
        };
        assert_eq!(
            state.grip_among(2, released, 1..3),
            Some(Reorder { from: 2, to: 1 })
        );
        // The first alone among its places: it stays there, wherever it is dragged.
        state.grip_among(0, press, 0..1);
        state.grip_among(0, held(80.0), 0..1);
        assert_eq!(state.lifted_top(), Some(0.0));
        assert_eq!(state.grip_among(0, released, 0..1), None);
    }

    #[test]
    fn a_block_let_go_without_a_release_moves_nothing() {
        let mut state = column();
        let press = Response {
            pressed: true,
            ..held(0.0)
        };
        state.grip(0, press);
        state.grip(0, held(80.0));
        assert_eq!(state.lifted.map(|lifted| lifted.to), Some(2));
        // The pointer freed elsewhere (the grip not drawn when it came up): no move.
        assert_eq!(state.grip(0, Response::default()), None);
        assert_eq!(state.lifted(), None);
        state.grip(1, press);
        assert_eq!(state.lifted_height(), Some(30.0));
        state.let_go();
        assert_eq!((state.lifted(), state.lifted_height()), (None, None));
    }
}

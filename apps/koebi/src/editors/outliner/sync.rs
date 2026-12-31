//! An Outliner synced with a viewport lists only the pages the viewport shows, and the objects
//! on them, following its camera.
//!
//! The top bar's button makes the Outliner wait for the viewport ([`wait`]): each viewport of
//! the window lights under the pointer and takes the press ([`target`]); a press anywhere else,
//! a secondary press or Escape leaves the Outliner as it was. The button ends a sync. A sync
//! ends as well when its viewport closes, leaves the window or shows something else
//! ([`crate::editors::Editors`]).

use koebi_core::input::{CursorShape, Key};
use koebi_core::{Color, Rect};
use koebi_design::Resolve;
use koebi_i18n::n_;
use koebi_input::{ActionDef, ActionKind, Context, Hint, ModifierRule, Shortcut};
use koebi_render::{Corners, RectPrimitive};
use koebi_tokens::component;
use koebi_ui::{Layer, Ui, WidgetId};

use super::View;

/// The wait for a viewport to sync with: its keys apply wherever the pointer is.
pub(crate) const SYNC: Context = Context::new("outliner.sync");

/// Ends the wait for a viewport, the Outliner left as it was.
pub(crate) static SYNC_CANCEL: ActionDef = ActionDef {
    id: "outliner.sync.cancel",
    label: n_!("Cancel the sync"),
    description: n_!("Stops waiting for the viewport to sync the outliner with."),
    context: SYNC,
    defaults: &[Shortcut::key(Key::Escape).modifiers(ModifierRule::ANY)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Confirm, 8)),
};

/// The widget taking the presses outside the viewports while an Outliner waits.
const ELSEWHERE: u64 = u64::from_le_bytes(*b"sync-out");

/// The widget a viewport takes the press with while an Outliner waits.
const TARGET: u64 = u64::from_le_bytes(*b"sync-tgt");

/// How a viewport under the pointer lights while an Outliner waits, from its tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
struct TargetStyle {
    highlight: Color,
    frame: Color,
    frame_width: f32,
    radius: f32,
}

impl TargetStyle {
    fn resolve(tokens: &impl Resolve) -> Self {
        Self {
            highlight: tokens.get(component::OUTLINER_SYNC_HIGHLIGHT),
            frame: tokens.get(component::OUTLINER_SYNC_FRAME),
            frame_width: tokens.get(component::OUTLINER_SYNC_FRAME_WIDTH),
            radius: tokens.get(component::OUTLINER_SYNC_RADIUS),
        }
    }
}

impl View {
    /// The viewport this Outliner is synced with.
    pub(crate) fn synced(&self) -> Option<koebi_workspace::EditorId> {
        self.sync
    }

    /// Syncs this Outliner with `viewport`, or with none; it stops waiting for one.
    pub(crate) fn sync_with(&mut self, viewport: Option<koebi_workspace::EditorId>) {
        self.sync = viewport;
        self.waiting = false;
    }

    /// Whether this Outliner waits for the viewport to sync with.
    pub(crate) fn waits(&self) -> bool {
        self.waiting
    }

    /// Stops waiting for a viewport, the sync left as it was: the Outliner no longer shows.
    pub(crate) fn stop_waiting(&mut self) {
        self.waiting = false;
    }

    /// The top bar's button: ends the sync, or else waits for a viewport.
    pub(crate) fn toggle_sync(&mut self) {
        if self.sync.is_some() {
            self.sync_with(None);
        } else {
            self.waiting = !self.waiting;
        }
    }
}

/// While `view` waits for a viewport: takes the keys, and the presses outside the viewports over
/// the whole `window`. Escape or such a press ends the wait.
pub(super) fn wait(ui: &mut Ui<'_>, id: WidgetId, window: Rect, view: &mut View) {
    if !view.waiting {
        return;
    }
    ui.grab(SYNC);
    let response = ui.on_layer(Layer::MODAL, |ui| ui.interact(id.with(ELSEWHERE), window));
    if ui.triggered(&SYNC_CANCEL) {
        ui.consume(&SYNC_CANCEL);
        view.waiting = false;
    }
    if response.pressed || response.secondary_pressed {
        view.waiting = false;
    }
}

/// What a press on a viewport asks of the Outliner waiting for one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Picked {
    /// No press: the Outliner still waits.
    Nothing,
    /// A press: the Outliner syncs with the viewport.
    Sync,
    /// A secondary press: the Outliner stops waiting, as a press elsewhere does.
    Cancel,
}

/// Over a viewport in `rect` while an Outliner of the window waits for one: lights under the
/// pointer and takes the presses, which say what the Outliner does.
pub(crate) fn target(ui: &mut Ui<'_>, id: WidgetId, rect: Rect, tokens: &impl Resolve) -> Picked {
    let style = TargetStyle::resolve(tokens);
    // The overlay draws in the window's space, wherever the viewport lies.
    let rect = ui.window_rect(rect);
    ui.on_layer(Layer::OVERLAY, |ui| {
        let response = ui.interact_with_cursor(id.with(TARGET), rect, CursorShape::Pointer);
        if response.hovered {
            let corners = Corners {
                bottom_right: style.radius,
                bottom_left: style.radius,
                ..Corners::default()
            };
            ui.scene().push_rect(
                &RectPrimitive::new(rect, style.highlight)
                    .with_corner_radii(corners)
                    .with_border(style.frame_width, style.frame),
            );
        }
        if response.pressed {
            Picked::Sync
        } else if response.secondary_pressed {
            Picked::Cancel
        } else {
            Picked::Nothing
        }
    })
}

//! How the fields of a Viewport's sidebar, of a Properties editor and of the Node Graph's nodes
//! edit the document, the same in every tab.
//!
//! - **A drag** of a number field is a gesture of the editor ([`Session::begin`], its own
//!   owner): each frame applies the drag, which every viewport shows at once; the release
//!   keeps it as one undo step, Escape or a right click puts everything back exactly.
//! - **A drag lost** ends kept: its field reports neither the drag nor its end (its editor was
//!   not drawn a frame), or is not drawn at all ([`Edits::end_frame`]: its tab closed, what it
//!   edited is gone). A gesture of the editor ended elsewhere (the editor turned into another
//!   kind) is forgotten.
//! - **A color picker's changes** are a gesture too ([`Edits::answer_picker`]): its first change
//!   (of its color, or a choice in its palette) begins it, each change shows at once, its
//!   closing keeps them as one undo step, and the swatch of the color it opened with gives
//!   them all up; a picker whose field is not drawn ends kept, as a drag lost.
//! - **A typed value, a step, a notch of the wheel**, or a choice of another control, is one
//!   undo step of its own ([`Edits::once`]).

use koebi_doc::ops::OpError;
use koebi_doc::session::Owner;
use koebi_doc::{Document, Session};
use koebi_ui::{ColorFieldResponse, NumberFieldResponse, WidgetId};

use crate::operations::step_id;

/// The field that holds the editor's gesture open, if any: a number field dragged, a color
/// field whose picker changes its color.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Edits {
    /// The field holding the gesture.
    held: Option<WidgetId>,
    /// Whether that field answered on this frame.
    seen: bool,
}

impl Edits {
    /// Starts a frame of the editor as `owner`: a gesture ended elsewhere is forgotten.
    /// Whether a field holds the gesture: a number field being dragged, a picker's changes.
    pub(crate) const fn is_holding(&self) -> bool {
        self.held.is_some()
    }

    pub(crate) fn begin_frame(&mut self, session: &Session, owner: Owner) {
        if self.held.is_some() && session.owner() != Some(owner) {
            self.held = None;
        }
        self.seen = false;
    }

    /// Ends a frame of the editor: a gesture whose field did not answer ends kept.
    pub(crate) fn end_frame(&mut self, session: &mut Session, owner: Owner) {
        if !self.seen {
            self.settle(session, owner);
        }
    }

    /// Ends the gesture in progress, keeping what it did.
    fn settle(&mut self, session: &mut Session, owner: Owner) {
        if self.held.take().is_some() {
            session.commit(owner);
        }
    }

    /// Answers the number field `field`'s `response` as `owner`: `apply` edits the document
    /// with its value, as the drag's gesture or as one step named `step`. What fails is logged.
    pub(crate) fn answer<R>(
        &mut self,
        session: &mut Session,
        owner: Owner,
        field: WidgetId,
        step: &str,
        response: NumberFieldResponse,
        apply: impl FnOnce(&mut Document) -> Result<R, OpError>,
    ) {
        if response.dragging && self.held.is_none() && session.begin(owner, step).is_ok() {
            self.held = Some(field);
        }
        if self.held != Some(field) {
            // A typed value, a step or a notch: one step of its own.
            if response.changed && !response.cancelled() && !response.dragging {
                Self::once(session, step, apply);
            }
            return;
        }
        self.seen = true;
        // A drag the field no longer reports (its editor was not drawn a frame) ends kept.
        if !response.dragging && response.ended.is_none() {
            self.settle(session, owner);
            return;
        }
        if response.cancelled() {
            session.cancel(owner);
            self.held = None;
            return;
        }
        if response.changed
            && let Some(document) = session.gesture(owner)
            && let Err(error) = apply(document)
        {
            koebi_core::warn!("{} failed: {error:?}", step_id(step));
        }
        if response.ended.is_some() {
            session.commit(owner);
            self.held = None;
        }
    }

    /// Answers the color field `field`'s `response` as `owner`, its picker `open` or closed:
    /// the first change (of its color, or a choice in its palette) begins the gesture, `apply`
    /// edits the document with each, the picker's closing keeps them as one step named `step`.
    /// What fails is logged.
    pub(crate) fn answer_picker<R>(
        &mut self,
        session: &mut Session,
        owner: Owner,
        (field, step): (WidgetId, &str),
        (response, open): (ColorFieldResponse, bool),
        apply: impl FnOnce(&mut Document) -> Result<R, OpError>,
    ) {
        let is_change = response.changed || response.palette.is_some();
        let was_held = self.held == Some(field);
        if is_change && self.held.is_none() && session.begin(owner, step).is_ok() {
            self.held = Some(field);
        }
        // Another gesture running dims the field, which closes its picker: nothing to answer.
        if self.held != Some(field) {
            return;
        }
        self.seen = true;
        // The color it opened with brought back: all it did, undone exactly (a swatch it
        // followed, recolored or added with it).
        if response.restored && was_held {
            session.cancel(owner);
            self.held = None;
            return;
        }
        if is_change
            && let Some(document) = session.gesture(owner)
            && let Err(error) = apply(document)
        {
            koebi_core::warn!("{} failed: {error:?}", step_id(step));
        }
        if !open {
            self.settle(session, owner);
        }
    }

    /// Edits the document with `apply` as one step named `step`: what it gave, or `None` when
    /// it failed, which is logged.
    pub(crate) fn once<R>(
        session: &mut Session,
        step: &str,
        apply: impl FnOnce(&mut Document) -> Result<R, OpError>,
    ) -> Option<R> {
        session
            .run(step, apply)
            .inspect_err(|error| koebi_core::warn!("{} failed: {error:?}", step_id(step)))
            .ok()
    }
}

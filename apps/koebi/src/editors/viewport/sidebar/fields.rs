//! How the sidebar's fields edit the document, the same in every tab.
//!
//! - **A drag** of a number field is a gesture of the sidebar ([`Session::begin`], its own
//!   [`owner`](super::owner)): each frame applies the drag, which every viewport shows at once;
//!   the release keeps it as one undo step, Escape or a right click puts everything back exactly.
//! - **A drag lost** ends kept: its field reports neither the drag nor its end (its editor was
//!   not drawn a frame), or is not drawn at all ([`Edits::end_frame`]: its tab closed, what it
//!   edited is gone). A gesture of the sidebar ended elsewhere (its editor turned into another
//!   kind) is forgotten.
//! - **A typed value, a step, a notch of the wheel**, or a choice of another control, is one
//!   undo step of its own ([`Edits::once`]).

use koebi_doc::ops::OpError;
use koebi_doc::session::Owner;
use koebi_doc::{Document, Session};
use koebi_ui::{NumberFieldResponse, WidgetId};

/// The drag of a field that holds the sidebar's gesture open, if any.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Edits {
    /// The field dragged.
    dragged: Option<WidgetId>,
    /// Whether that field answered on this frame.
    seen: bool,
}

impl Edits {
    /// Starts a frame of the sidebar as `owner`: a drag whose gesture ended elsewhere is
    /// forgotten.
    pub(super) fn begin_frame(&mut self, session: &Session, owner: Owner) {
        if self.dragged.is_some() && session.owner() != Some(owner) {
            self.dragged = None;
        }
        self.seen = false;
    }

    /// Ends a frame of the sidebar: a drag whose field did not answer ends kept.
    pub(super) fn end_frame(&mut self, session: &mut Session, owner: Owner) {
        if !self.seen {
            self.settle(session, owner);
        }
    }

    /// Ends the drag in progress, keeping what it did.
    fn settle(&mut self, session: &mut Session, owner: Owner) {
        if self.dragged.take().is_some() {
            session.commit(owner);
        }
    }

    /// Answers the number field `field`'s `response` as `owner`: `apply` edits the document
    /// with its value, as the drag's gesture or as one step named `step`. What fails is logged.
    pub(super) fn answer<R>(
        &mut self,
        session: &mut Session,
        owner: Owner,
        field: WidgetId,
        step: &str,
        response: NumberFieldResponse,
        apply: impl FnOnce(&mut Document) -> Result<R, OpError>,
    ) {
        if response.dragging && self.dragged.is_none() && session.begin(owner, step).is_ok() {
            self.dragged = Some(field);
        }
        if self.dragged != Some(field) {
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
            self.dragged = None;
            return;
        }
        if response.changed
            && let Some(document) = session.gesture(owner)
            && let Err(error) = apply(document)
        {
            koebi_core::warn!("{step} failed: {error:?}");
        }
        if response.ended.is_some() {
            session.commit(owner);
            self.dragged = None;
        }
    }

    /// Edits the document with `apply` as one step named `step`; what fails is logged.
    pub(super) fn once<R>(
        session: &mut Session,
        step: &str,
        apply: impl FnOnce(&mut Document) -> Result<R, OpError>,
    ) {
        if let Err(error) = session.run(step, apply) {
            koebi_core::warn!("{step} failed: {error:?}");
        }
    }
}

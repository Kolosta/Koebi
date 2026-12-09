//! Edit mode's element modes (1, 2, 3): whether clicks and boxes pick points and handles,
//! segments or faces ([`ElementMode`]), each shown as it picks ([`crate::elements`]).
//!
//! - **The selection stays a selection of points:** a segment is selected when its two points
//!   are, a face when all its points are. Every operation of points works in every mode.
//! - **Going up** (points to segments, either to faces) keeps of the selection what the new mode
//!   shows: the points of whole segments, or of whole faces; handles and lone points go, as one
//!   step of the selection ([`koebi_geom::select_segments`], [`koebi_geom::select_faces`]).
//!   Going down keeps it as it is.
//! - **The mode is the session's** ([`EditContext::element_mode`]), which every viewport shares, as
//!   the pivot point is: it is no step of the history, and stays when Edit mode is left. An undo,
//!   Select Less or a merge may leave points no whole segment or face holds: the viewport shows
//!   them as Point mode does ([`crate::elements`]), so that nothing selected goes unseen.
//!
//! [`EditContext::element_mode`]: koebi_doc::session::EditContext::elements

use koebi_core::input::Key;
use koebi_doc::session::{ElementMode, Part};
use koebi_doc::{Mode, Selection, Session};
use koebi_i18n::n_;
use koebi_icons::IconId;
use koebi_input::{ActionDef, ActionGroup, Shortcut};

use super::action;
use super::select::{edited, point};
use crate::operations::{APPLICATION, Operation, Outcome};

/// Picks and shows points and handles.
pub(crate) static POINTS: ActionDef = action(
    "edit.element-points",
    n_!("Point Mode"),
    n_!("Clicks and boxes pick the points and the handles of the paths edited."),
    &[Shortcut::key(Key::Digit1)],
);

/// Picks and shows segments.
pub(crate) static SEGMENTS: ActionDef = action(
    "edit.element-segments",
    n_!("Segment Mode"),
    n_!(
        "Clicks and boxes pick the segments between points, and select their two points; the \
        selection keeps the points of whole segments."
    ),
    &[Shortcut::key(Key::Digit2)],
);

/// Picks and shows faces.
pub(crate) static FACES: ActionDef = action(
    "edit.element-faces",
    n_!("Face Mode"),
    n_!(
        "Clicks and boxes pick the closed subpaths, by their dot or inside, and select all their \
        points; the selection keeps the points of whole faces."
    ),
    &[Shortcut::key(Key::Digit3)],
);

/// The actions of the element modes, for the keymap.
pub(crate) static ACTIONS: ActionGroup = ActionGroup {
    name: n_!("Edit Mode Elements"),
    actions: &[&POINTS, &SEGMENTS, &FACES],
};

/// A change of the element mode: its action, and the mode it chooses.
#[derive(Debug)]
pub(crate) struct ChooseElements {
    action: &'static ActionDef,
    mode: ElementMode,
}

/// The element modes' operations, Point, Segment and Face, in that order.
pub(crate) static OPERATIONS: [&dyn Operation; 3] = [
    &ChooseElements {
        action: &POINTS,
        mode: ElementMode::Point,
    },
    &ChooseElements {
        action: &SEGMENTS,
        mode: ElementMode::Segment,
    },
    &ChooseElements {
        action: &FACES,
        mode: ElementMode::Face,
    },
];

/// Each mode with its action and its icon, in the order of the header's buttons.
pub(crate) const MODES: [(ElementMode, &ActionDef, IconId); 3] = [
    (ElementMode::Point, &POINTS, koebi_icons::elements::POINT),
    (
        ElementMode::Segment,
        &SEGMENTS,
        koebi_icons::elements::SEGMENT,
    ),
    (ElementMode::Face, &FACES, koebi_icons::elements::FACE),
];

/// What going up keeps of a path's points, `selected` by subpath and anchor index:
/// [`koebi_geom::select_segments`] or [`koebi_geom::select_faces`].
type Flush = fn(&koebi_geom::Path, &dyn Fn(usize, usize) -> bool) -> Vec<(usize, usize)>;

/// What `selection` keeps of the paths `session` edits going up to `mode`: the points of whole
/// segments or faces, without handles. Going to points keeps it all.
fn flushed(session: &Session, mut selection: Selection, mode: ElementMode) -> Selection {
    let whole: Flush = match mode {
        ElementMode::Point => return selection,
        ElementMode::Segment => koebi_geom::select_segments,
        ElementMode::Face => koebi_geom::select_faces,
    };
    for (object, path) in edited(session) {
        let elements = selection.elements_of(object);
        if elements.is_empty() {
            continue;
        }
        let selected = |s: usize, a: usize| {
            point(object, (s, a)).is_some_and(|point| elements.binary_search(&point).is_ok())
        };
        let kept = whole(path, &selected);
        selection.remap_elements(object, |element| {
            let at = (element.subpath as usize, element.anchor as usize);
            (element.part == Part::Point && kept.binary_search(&at).is_ok()).then_some(element)
        });
    }
    selection
}

impl Operation for ChooseElements {
    fn action(&self) -> &'static ActionDef {
        self.action
    }

    fn poll(&self, session: &Session) -> bool {
        session.owner().is_none()
            && session.mode() == Mode::Edit
            && session.context().element_mode != self.mode
    }

    fn run(&self, session: &mut Session) -> Outcome {
        let from = session.context().element_mode;
        session.context_mut().element_mode = self.mode;
        if self.mode > from {
            let selection = flushed(session, session.selection().clone(), self.mode);
            if selection != *session.selection() && session.select(APPLICATION, selection).is_err()
            {
                koebi_core::debug!("the selection waits for another editor's change");
            }
        }
        Outcome::Done(None)
    }
}

#[cfg(test)]
mod tests;

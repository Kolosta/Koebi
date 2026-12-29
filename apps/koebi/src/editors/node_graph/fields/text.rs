//! The text fields of the inputs of text no link enters. A field edits a text of its own, from
//! the press that starts the edit to its end, which keeps it as one step when it changed;
//! Escape gives it up. What is edited follows what the field says each frame, so that it never
//! drifts from it: one field edits at a time, another that starts keeps the last one's edit
//! first (that field hears of its end only when next drawn), and an edit whose field is no
//! longer drawn ends kept, as the field itself ends it.

use std::sync::Arc;

use koebi_core::Rect;
use koebi_doc::{NodeId, Text, Value};
use koebi_ui::{TextField, Ui, WidgetId};

use super::{Answered, States};

/// What the text fields keep between frames.
#[derive(Clone, Debug, Default)]
pub(super) struct Texts {
    /// The field editing, and its input.
    editing: Option<(WidgetId, (NodeId, usize))>,
    /// Whether that field was drawn this frame.
    is_drawn: bool,
    /// The text it edits.
    text: String,
    /// The text it started with.
    original: String,
    /// The text of a field not editing, written again for each: no room made per frame.
    shown: String,
}

/// The edit of a field kept: the field, its input and its text.
pub(super) type Kept = (WidgetId, (NodeId, usize), Value);

impl Texts {
    /// Starts a frame: no field drawn yet.
    pub(super) const fn begin(&mut self) {
        self.is_drawn = false;
    }

    /// The edit of the field editing, which ends: its text when it changed.
    fn end(&mut self) -> Option<Kept> {
        let (field, at) = self.editing.take()?;
        (self.text != self.original)
            .then(|| (field, at, Value::Text(Text(Arc::from(self.text.as_str())))))
    }

    /// Ends the edit of a field not drawn this frame, which its field ended too: its text when it
    /// changed.
    pub(super) fn settle(&mut self) -> Option<Kept> {
        if self.is_drawn { None } else { self.end() }
    }

    /// Whether a field edits.
    pub(super) const fn is_active(&self) -> bool {
        self.editing.is_some()
    }

    /// Whether field `id` is the one editing.
    fn is_editing(&self, id: WidgetId) -> bool {
        self.editing.is_some_and(|(field, _)| field == id)
    }
}

/// Shows text field `id` of input `at`, holding `stored`, in `place`, and records what it
/// answered.
pub(super) fn text(
    ui: &mut Ui<'_>,
    id: WidgetId,
    (at, stored): ((NodeId, usize), &str),
    place: Rect,
    states: &mut States,
) {
    let texts = &mut states.texts;
    let was_editing = texts.is_editing(id);
    if !was_editing {
        texts.shown.clear();
        texts.shown.push_str(stored);
    }
    let edited = if was_editing {
        &mut texts.text
    } else {
        &mut texts.shown
    };
    let response = TextField::new(id, edited)
        .enabled(states.is_idle)
        .show(ui, place);
    // Its edit ended, or the field holds none any more: kept, unless given up.
    if was_editing && (!response.editing || response.ended.is_some()) {
        let kept = states.texts.end();
        if !response.cancelled()
            && let Some((field, at, value)) = kept
        {
            states.answer(field, at, Answered::Once(value));
        }
    }
    // It edits, followed from now on: the last field's edit kept first.
    if response.editing && !states.texts.is_editing(id) {
        if let Some((field, at, value)) = states.texts.end() {
            states.answer(field, at, Answered::Once(value));
        }
        let texts = &mut states.texts;
        texts.editing = Some((id, at));
        texts.original.clear();
        texts.original.push_str(stored);
        if !was_editing {
            texts.text.clear();
            texts.text.push_str(&texts.shown);
        }
    }
    if states.texts.is_editing(id) {
        states.texts.is_drawn = true;
    }
}

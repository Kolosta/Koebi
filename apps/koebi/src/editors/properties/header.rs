//! The header of a Properties editor's object tabs ([`super`]): the icon of the active
//! object's kind, with its tooltip, and its name in a field that renames it, one undo step
//! once confirmed. An empty name, or the same, changes nothing.

use koebi_core::Rect;
use koebi_doc::{NodeId, ops};
use koebi_i18n::n_;
use koebi_ui::{TextField, Ui, WidgetId};

use super::kind_of;
use crate::editors::fields::Edits;
use crate::editors::placement::Editing;

/// The name field's text: the active object's name while it is not edited.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Name {
    /// What the field shows.
    pub(super) text: String,
    /// The object whose name it holds.
    pub(super) of: Option<NodeId>,
    /// Whether the field was editing on the last frame: its text is then the user's.
    pub(super) editing: bool,
}

/// The header in `rect`: the icon of `object`'s kind, and its name in a field that renames it.
pub(super) fn header(
    ui: &mut Ui<'_>,
    id: WidgetId,
    rect: Rect,
    editing: &mut Editing<'_>,
    name: &mut Name,
    object: NodeId,
) {
    let named = editing
        .session
        .document()
        .graph()
        .node(object)
        .map_or("", |node| node.name.as_str());
    // The field shows the object's name, copied when it differs only, into the text's own
    // room: out of an edit, as a rename made elsewhere changes it; at once when another object
    // shows, an edit of the other's name going on over this one's.
    if name.of != Some(object) || (!name.editing && name.text != named) {
        name.text.clear();
        name.text.push_str(named);
        name.of = Some(object);
    }
    let (icon, kind) = kind_of(editing.session, object);
    let response = TextField::new(id, &mut name.text)
        .icon(icon)
        .enabled(editing.session.may_edit(editing.owner))
        .show(ui, rect);
    ui.tooltip(id, kind, rect);
    name.editing = response.editing;
    if response.confirmed() && name.of == Some(object) {
        let text = name.text.trim();
        let same = editing
            .session
            .document()
            .graph()
            .node(object)
            .is_some_and(|node| node.name == text);
        if !text.is_empty() && !same {
            Edits::once(editing.session, n_!("Rename"), |document| {
                ops::rename(document, object, text)
            });
        }
    }
}

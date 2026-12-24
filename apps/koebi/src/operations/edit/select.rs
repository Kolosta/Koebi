//! Edit mode's selection of points, and the points it hides ([ADR 0032]): every point, none or
//! the others; more or fewer along the subpaths, the subpaths linked; points hidden and shown
//! again ([`koebi_geom`]'s choices).
//!
//! - **The points shown count** ([`koebi_geom::shown_points`]): a hidden point is never
//!   selected, and a junction is its lead.
//! - **A point chosen is selected whole:** its point, the parts of it already selected staying;
//!   a point left loses every part. The active element stays while it is chosen.
//! - **Selecting is a step of the history**, as in Object mode. **Hiding and revealing** change
//!   the paths, whose anchors keep whether they are hidden (in the file too): one undo step each.
//!   Hiding deselects what it hides; revealing selects what it shows again, as Blender does.
//!
//! [ADR 0032]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0032-editing-across-editors.md

use koebi_core::input::{Key, ModifierKey};
use koebi_doc::ops::{self, OpError, Shape};
use koebi_doc::session::{Element, Part};
use koebi_doc::{Mode, NodeId, Selection, Session};
use koebi_geom::Path;
use koebi_i18n::n_;
use koebi_input::{ActionDef, ActionGroup, ActionKind, Hint, Shortcut};

use super::action;
use super::paths::touched;
use crate::operations::{APPLICATION, Menu, Operation, Outcome};

/// Selects every point shown.
pub(crate) static SELECT_ALL: ActionDef = ActionDef {
    hint: Some(Hint::new(ActionKind::Select, 3)),
    ..action(
        "edit.select-all",
        n_!("Select All"),
        n_!("Selects every point shown of the paths edited."),
        &[Shortcut::key(Key::A)],
    )
};

/// Deselects every point.
pub(crate) static DESELECT_ALL: ActionDef = ActionDef {
    hint: Some(Hint::new(ActionKind::Select, 4)),
    ..action(
        "edit.deselect-all",
        n_!("Deselect All"),
        n_!("Deselects every point and handle."),
        &[Shortcut::key(Key::A).with(ModifierKey::Alt)],
    )
};

/// Selects the points shown that are not selected, and deselects the others.
pub(crate) static SELECT_INVERT: ActionDef = action(
    "edit.select-invert",
    n_!("Invert Selection"),
    n_!("Selects the points shown that are not selected, and deselects those that are."),
    &[Shortcut::key(Key::I).primary()],
);

/// Selects the neighbours of the selected points.
pub(crate) static SELECT_MORE: ActionDef = action(
    "edit.select-more",
    n_!("Select More"),
    n_!("Selects the points beside the selected ones along their subpaths."),
    &[Shortcut::key(Key::KeypadPlus).primary()],
);

/// Deselects the points at the edge of the selection.
pub(crate) static SELECT_LESS: ActionDef = action(
    "edit.select-less",
    n_!("Select Less"),
    n_!(
        "Deselects the selected points at the edge of the selection: those beside a point that \
        is not selected."
    ),
    &[Shortcut::key(Key::KeypadMinus).primary()],
);

/// Selects the points of the subpaths of the selected ones.
pub(crate) static SELECT_LINKED: ActionDef = action(
    "edit.select-linked",
    n_!("Select Linked"),
    n_!(
        "Selects every point of the subpaths of the selected points, and of the subpaths joined \
        to them by a shared point."
    ),
    &[Shortcut::key(Key::L).primary()],
);

/// Hides the selected points.
pub(crate) static HIDE: ActionDef = action(
    "edit.hide",
    n_!("Hide"),
    n_!(
        "Hides the selected points: their curves draw as before, but they are neither shown nor \
        picked."
    ),
    &[Shortcut::key(Key::H)],
);

/// Hides the points not selected.
pub(crate) static HIDE_UNSELECTED: ActionDef = action(
    "edit.hide-unselected",
    n_!("Hide Unselected"),
    n_!("Hides every point shown that is not selected."),
    &[Shortcut::key(Key::H).with(ModifierKey::Shift)],
);

/// Shows the hidden points again.
pub(crate) static REVEAL: ActionDef = action(
    "edit.reveal",
    n_!("Reveal Hidden"),
    n_!("Shows the hidden points of the paths edited again, and selects them."),
    &[Shortcut::key(Key::H).with(ModifierKey::Alt)],
);

/// The actions of Edit mode's selection, for the keymap.
pub(crate) static ACTIONS: ActionGroup = ActionGroup {
    name: n_!("Edit Mode Selection"),
    actions: &[
        &SELECT_ALL,
        &DESELECT_ALL,
        &SELECT_INVERT,
        &SELECT_MORE,
        &SELECT_LESS,
        &SELECT_LINKED,
        &HIDE,
        &HIDE_UNSELECTED,
        &REVEAL,
    ],
};

/// The *Select* menu of Edit mode.
pub(crate) static SELECT: Menu = Menu {
    title: n_!("Select"),
    items: &[
        Some(&SELECT_ALL),
        Some(&DESELECT_ALL),
        Some(&SELECT_INVERT),
        None,
        Some(&SELECT_MORE),
        Some(&SELECT_LESS),
        Some(&SELECT_LINKED),
    ],
};

/// The *Show/Hide* menu of Edit mode.
pub(crate) static SHOW_HIDE: Menu = Menu {
    title: n_!("Show/Hide"),
    items: &[Some(&HIDE), Some(&HIDE_UNSELECTED), Some(&REVEAL)],
};

/// What becomes of the points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    /// Every point shown.
    All,
    /// None.
    Nothing,
    /// The points shown not selected.
    Invert,
    /// The selected points and their neighbours.
    More,
    /// The selected points but the selection's edge.
    Less,
    /// The points of the subpaths linked to the selected ones.
    Linked,
    /// The selected points hidden, or the others when `others`.
    Hide { others: bool },
    /// The hidden points shown again.
    Reveal,
}

/// An operation of Edit mode's selection: its action, and what it chooses.
#[derive(Debug)]
pub(crate) struct PointSelection {
    action: &'static ActionDef,
    choice: Choice,
}

/// Edit mode's selection operations.
pub(crate) static OPERATIONS: [&dyn Operation; 9] = [
    &PointSelection {
        action: &SELECT_ALL,
        choice: Choice::All,
    },
    &PointSelection {
        action: &DESELECT_ALL,
        choice: Choice::Nothing,
    },
    &PointSelection {
        action: &SELECT_INVERT,
        choice: Choice::Invert,
    },
    &PointSelection {
        action: &SELECT_MORE,
        choice: Choice::More,
    },
    &PointSelection {
        action: &SELECT_LESS,
        choice: Choice::Less,
    },
    &PointSelection {
        action: &SELECT_LINKED,
        choice: Choice::Linked,
    },
    &PointSelection {
        action: &HIDE,
        choice: Choice::Hide { others: false },
    },
    &PointSelection {
        action: &HIDE_UNSELECTED,
        choice: Choice::Hide { others: true },
    },
    &PointSelection {
        action: &REVEAL,
        choice: Choice::Reveal,
    },
];

/// The paths edited, each with its path.
pub(super) fn edited(session: &Session) -> impl Iterator<Item = (NodeId, &Path)> + '_ {
    let document = session.document();
    ops::edited_paths(document)
        .filter_map(move |object| ops::path_of(document, object).map(|path| (object, &**path)))
}

/// The point `(subpath, anchor)` of `object`.
pub(super) fn point(object: NodeId, (subpath, anchor): (usize, usize)) -> Option<Element> {
    Some(Element {
        object,
        subpath: u32::try_from(subpath).ok()?,
        anchor: u32::try_from(anchor).ok()?,
        part: Part::Point,
    })
}

/// The anchor of `element`, by subpath and anchor index.
const fn anchor_of(element: &Element) -> (usize, usize) {
    (element.subpath as usize, element.anchor as usize)
}

/// Selects the points `chosen` (sorted) of `object` in `selection`, alone among its points:
/// the parts of each already selected stay, those of the others go.
fn choose(selection: &mut Selection, object: NodeId, chosen: &[(usize, usize)]) {
    selection.remap_elements(object, |element| {
        chosen
            .binary_search(&anchor_of(&element))
            .is_ok()
            .then_some(element)
    });
    for &at in chosen {
        if let Some(element) = point(object, at) {
            selection.select_element(element);
        }
    }
}

impl Choice {
    /// The points of `path` chosen when `selected` says which of its anchors have a part
    /// selected; `None` for a change of the path.
    fn points(
        self,
        path: &Path,
        selected: &dyn Fn(usize, usize) -> bool,
    ) -> Option<Vec<(usize, usize)>> {
        Some(match self {
            Self::All => koebi_geom::shown_points(path),
            Self::Nothing => Vec::new(),
            Self::Invert => {
                let mut shown = koebi_geom::shown_points(path);
                shown.retain(|&(s, a)| !selected(s, a));
                shown
            }
            Self::More => koebi_geom::select_more(path, selected),
            Self::Less => koebi_geom::select_less(path, selected),
            Self::Linked => koebi_geom::select_linked(path, selected),
            Self::Hide { .. } | Self::Reveal => return None,
        })
    }

    /// Whether it has something to do with `path`, the path of `object`, `elements` its
    /// selected parts. Menus ask every frame: it allocates nothing.
    fn applies(self, object: NodeId, path: &Path, elements: &[Element]) -> bool {
        match self {
            Self::All => any_shown(path, |at| {
                point(object, at).is_some_and(|point| elements.binary_search(&point).is_err())
            }),
            Self::Nothing
            | Self::More
            | Self::Less
            | Self::Linked
            | Self::Hide { others: false } => !elements.is_empty(),
            Self::Invert => any_shown(path, |_| true),
            Self::Hide { others: true } => any_shown(path, |(s, a)| !touched(elements, s, a)),
            Self::Reveal => path
                .subpaths
                .iter()
                .any(|subpath| subpath.anchors.iter().any(|anchor| anchor.hidden)),
        }
    }
}

/// Whether a point `path` shows passes `test` (by subpath and anchor index), without the list
/// [`koebi_geom::shown_points`] makes: an anchor neither hidden nor a junction's follower.
fn any_shown(path: &Path, test: impl Fn((usize, usize)) -> bool) -> bool {
    path.subpaths.iter().enumerate().any(|(s, subpath)| {
        subpath.anchors.iter().enumerate().any(|(a, anchor)| {
            !anchor.hidden && test((s, a)) && (anchor.junction.is_none() || path.is_lead(s, a))
        })
    })
}

impl PointSelection {
    /// Hides or reveals points, as one step of the paths changed.
    fn change_paths(&self, session: &mut Session) -> Outcome {
        let mut changes = Vec::new();
        for (object, original) in edited(session) {
            let elements = session.selection().elements_of(object);
            let selected = |s: usize, a: usize| touched(elements, s, a);
            let mut path = original.clone();
            let revealed = match self.choice {
                Choice::Hide { others } => {
                    koebi_geom::hide_points(&mut path, &selected, others);
                    Vec::new()
                }
                _ => koebi_geom::reveal_points(&mut path),
            };
            if path != *original {
                changes.push((object, path, revealed));
            }
        }
        if changes.is_empty() {
            return Outcome::Nothing;
        }
        let label = self.action.label;
        let ran = session.run(label, |document| {
            let mut selection = document.selection().clone();
            for (object, path, revealed) in changes {
                // What is hidden is no longer selected; what is revealed is.
                let shown = |element: Element| {
                    let (s, a) = anchor_of(&element);
                    let anchor = path.subpaths.get(s)?.anchors.get(a)?;
                    (!anchor.hidden).then_some(element)
                };
                selection.remap_elements(object, shown);
                for at in revealed {
                    if let Some(element) = point(object, at) {
                        selection.select_element(element);
                    }
                }
                ops::reshape(document, object, Shape::Path(path))?;
            }
            document.select(selection, label);
            Ok::<(), OpError>(())
        });
        match ran {
            Ok(()) => Outcome::Done(None),
            Err(error) => {
                koebi_core::warn!("the points could not be hidden or shown: {error:?}");
                Outcome::Nothing
            }
        }
    }
}

impl Operation for PointSelection {
    fn action(&self) -> &'static ActionDef {
        self.action
    }

    fn poll(&self, session: &Session) -> bool {
        let selection = session.selection();
        session.owner().is_none()
            && session.mode() == Mode::Edit
            && edited(session).any(|(object, path)| {
                self.choice
                    .applies(object, path, selection.elements_of(object))
            })
    }

    fn run(&self, session: &mut Session) -> Outcome {
        if matches!(self.choice, Choice::Hide { .. } | Choice::Reveal) {
            return self.change_paths(session);
        }
        let mut selection = session.selection().clone();
        for (object, path) in edited(session) {
            let elements = selection.elements_of(object).to_vec();
            let selected = |s: usize, a: usize| touched(&elements, s, a);
            if let Some(chosen) = self.choice.points(path, &selected) {
                choose(&mut selection, object, &chosen);
            }
        }
        if selection == *session.selection() {
            return Outcome::Nothing;
        }
        match session.select(APPLICATION, selection) {
            Ok(()) => Outcome::Done(None),
            Err(_) => Outcome::Nothing,
        }
    }
}

#[cfg(test)]
mod tests;

//! Edit mode's operations ([ADR 0032]): what becomes of the selected points of the paths edited.
//! Their handles' kind, their subpaths' spline, closed or open; points merged or deleted, the
//! segments between them deleted ([`koebi_geom`]'s edits).
//!
//! - **One undo step each,** the selection following the points: points merged are one point,
//!   selected; points and handles gone are no longer selected ([`Remap`]).
//! - **A point counts as selected** when any of its parts is: its point or a handle.
//! - **Menus lead to them** ([`Menu`]): *Handles* (V), *Merge* (M) and *Delete* (X) over the
//!   canvas, and as submenus of its context menu. Alt+C toggles cyclic, Delete deletes points.
//! - **Merging by distance** fuses selected points a tenth of a millimetre apart at most, or
//!   chains of such: doubled points, as drawing or merging leaves them.
//! - **Choosing and hiding points** are in [`select`].
//!
//! [ADR 0032]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0032-editing-across-editors.md

use koebi_core::input::{Key, ModifierKey};
use koebi_doc::ops::{self, OpError, Shape};
use koebi_doc::session::{Element, Part};
use koebi_doc::{Mode, NodeId, Session, transforms};
use koebi_geom::{Affine, HandleKind, Path, Point, Remap, SplineKind, Vector};
use koebi_i18n::n_;
use koebi_input::{ActionDef, ActionGroup, ActionKind, Hint, Shortcut};

use super::{Operation, Outcome};
use crate::editors::viewport::EDIT_MODE;

pub(crate) mod select;

/// An action of Edit mode, `defaults` its shortcuts.
const fn action(
    id: &'static str,
    label: &'static str,
    description: &'static str,
    defaults: &'static [Shortcut],
) -> ActionDef {
    ActionDef {
        id,
        label,
        description,
        context: EDIT_MODE,
        defaults,
        repeats: false,
        when: None,
        hint: None,
    }
}

/// An action opening a menu over the canvas with `defaults`, shown in the status bar.
const fn menu_action(
    id: &'static str,
    label: &'static str,
    description: &'static str,
    defaults: &'static [Shortcut],
) -> ActionDef {
    ActionDef {
        hint: Some(Hint::new(ActionKind::Edit, 2)),
        ..action(id, label, description, defaults)
    }
}

/// Opens the *Handles* menu.
pub(crate) static HANDLES_MENU: ActionDef = menu_action(
    "edit.handles-menu",
    n_!("Handles"),
    n_!("Opens the menu of the selected points' handles: their kind, or none."),
    &[Shortcut::key(Key::V)],
);

/// Opens the *Merge* menu.
pub(crate) static MERGE_MENU: ActionDef = menu_action(
    "edit.merge-menu",
    n_!("Merge"),
    n_!("Opens the menu of the ways to merge the selected points."),
    &[Shortcut::key(Key::M)],
);

/// Opens the *Delete* menu.
pub(crate) static DELETE_MENU: ActionDef = menu_action(
    "edit.delete-menu",
    n_!("Delete"),
    n_!("Opens the menu of what to delete: the selected points, or the segments between them."),
    &[Shortcut::key(Key::X)],
);

/// Makes the selected points corners.
pub(crate) static CORNER_HANDLES: ActionDef = action(
    "edit.handles-corner",
    n_!("Corner Handles"),
    n_!("Makes the selected points corners: each handle moves on its own."),
    &[],
);

/// Makes the selected points smooth.
pub(crate) static SMOOTH_HANDLES: ActionDef = action(
    "edit.handles-smooth",
    n_!("Smooth Handles"),
    n_!("Makes the selected points smooth: their handles stay on one line, each its length."),
    &[],
);

/// Makes the selected points symmetric.
pub(crate) static SYMMETRIC_HANDLES: ActionDef = action(
    "edit.handles-symmetric",
    n_!("Symmetric Handles"),
    n_!("Makes the selected points symmetric: their handles stay on one line, of one length."),
    &[],
);

/// Makes the selected points automatic.
pub(crate) static AUTO_HANDLES: ActionDef = action(
    "edit.handles-auto",
    n_!("Automatic Handles"),
    n_!(
        "Makes the selected points automatic: their handles follow the points around them, for \
        a smooth curve."
    ),
    &[],
);

/// Makes the selected points vectors.
pub(crate) static VECTOR_HANDLES: ActionDef = action(
    "edit.handles-vector",
    n_!("Vector Handles"),
    n_!(
        "Makes the selected points vectors: their handles point at the points around them, for \
        straight segments."
    ),
    &[],
);

/// Takes the handles of the selected points away.
pub(crate) static REMOVE_HANDLES: ActionDef = action(
    "edit.handles-remove",
    n_!("Remove Handles"),
    n_!("Takes the handles of the selected points away: they become sharp corners."),
    &[],
);

/// Makes the subpaths of the selected points Bézier curves.
pub(crate) static MAKE_BEZIER: ActionDef = action(
    "edit.spline-bezier",
    n_!("Make Bézier"),
    n_!(
        "Makes the subpaths of the selected points Bézier curves, keeping their shape; \
        polylines stay straight until their points get handles."
    ),
    &[],
);

/// Makes the subpaths of the selected points polylines.
pub(crate) static MAKE_POLY: ActionDef = action(
    "edit.spline-poly",
    n_!("Make Polyline"),
    n_!("Makes the subpaths of the selected points polylines: straight lines between the points."),
    &[],
);

/// Makes the subpaths of the selected points NURBS curves.
pub(crate) static MAKE_NURBS: ActionDef = action(
    "edit.spline-nurbs",
    n_!("Make NURBS"),
    n_!(
        "Makes the subpaths of the selected points NURBS curves: Bézier curves keep their shape, \
        polylines round their corners."
    ),
    &[],
);

/// Closes or opens the subpaths of the selected points.
pub(crate) static TOGGLE_CYCLIC: ActionDef = action(
    "edit.toggle-cyclic",
    n_!("Toggle Cyclic"),
    n_!("Closes the open subpaths of the selected points, and opens the closed ones."),
    &[Shortcut::key(Key::C).with(ModifierKey::Alt)],
);

/// Merges the selected points at their center.
pub(crate) static MERGE_AT_CENTER: ActionDef = action(
    "edit.merge-center",
    n_!("Merge at Center"),
    n_!(
        "Merges the selected points into one, at their mean; ends of open subpaths meeting \
        there join."
    ),
    &[],
);

/// Merges the selected points at the 2D cursor.
pub(crate) static MERGE_AT_CURSOR: ActionDef = action(
    "edit.merge-cursor",
    n_!("Merge at Cursor"),
    n_!("Merges the selected points into one, at the 2D cursor."),
    &[],
);

/// Merges the selected points at the active one.
pub(crate) static MERGE_AT_ACTIVE: ActionDef = action(
    "edit.merge-active",
    n_!("Merge at Active"),
    n_!("Merges the selected points into one, at the active point."),
    &[],
);

/// Merges the selected points that lie on one another.
pub(crate) static MERGE_BY_DISTANCE: ActionDef = action(
    "edit.merge-distance",
    n_!("Merge by Distance"),
    n_!(
        "Merges the selected points lying a tenth of a millimetre apart or less, each group at \
        its mean."
    ),
    &[],
);

/// Deletes the selected points.
pub(crate) static DELETE_POINTS: ActionDef = action(
    "edit.delete-points",
    n_!("Delete Points"),
    n_!("Deletes the selected points; their subpaths stay whole, joined across them."),
    &[Shortcut::key(Key::Delete)],
);

/// Deletes the segments between selected points.
pub(crate) static DELETE_SEGMENTS: ActionDef = action(
    "edit.delete-segments",
    n_!("Delete Segments"),
    n_!("Deletes the segments between selected points, splitting their subpaths there."),
    &[],
);

/// The actions of Edit mode's menus and operations, for the keymap.
pub(crate) static ACTIONS: ActionGroup = ActionGroup {
    name: n_!("Edit Mode"),
    actions: &[
        &HANDLES_MENU,
        &MERGE_MENU,
        &DELETE_MENU,
        &CORNER_HANDLES,
        &SMOOTH_HANDLES,
        &SYMMETRIC_HANDLES,
        &AUTO_HANDLES,
        &VECTOR_HANDLES,
        &REMOVE_HANDLES,
        &MAKE_BEZIER,
        &MAKE_POLY,
        &MAKE_NURBS,
        &TOGGLE_CYCLIC,
        &MERGE_AT_CENTER,
        &MERGE_AT_CURSOR,
        &MERGE_AT_ACTIVE,
        &MERGE_BY_DISTANCE,
        &DELETE_POINTS,
        &DELETE_SEGMENTS,
    ],
};

/// A menu of operations: a submenu of the canvas's context menu, which a key may open too.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Menu {
    /// Its title, a message to translate.
    pub(crate) title: &'static str,
    /// Its operations' actions, `None` for a line between groups.
    pub(crate) items: &'static [Option<&'static ActionDef>],
}

/// The *Handles* menu.
pub(crate) static HANDLES: Menu = Menu {
    title: n_!("Handles"),
    items: &[
        Some(&CORNER_HANDLES),
        Some(&SMOOTH_HANDLES),
        Some(&SYMMETRIC_HANDLES),
        Some(&AUTO_HANDLES),
        Some(&VECTOR_HANDLES),
        None,
        Some(&REMOVE_HANDLES),
    ],
};

/// The *Spline* menu.
pub(crate) static SPLINE: Menu = Menu {
    title: n_!("Spline"),
    items: &[Some(&MAKE_BEZIER), Some(&MAKE_POLY), Some(&MAKE_NURBS)],
};

/// The *Merge* menu.
pub(crate) static MERGE: Menu = Menu {
    title: n_!("Merge"),
    items: &[
        Some(&MERGE_AT_CENTER),
        Some(&MERGE_AT_CURSOR),
        Some(&MERGE_AT_ACTIVE),
        None,
        Some(&MERGE_BY_DISTANCE),
    ],
};

/// The *Delete* menu.
pub(crate) static DELETE: Menu = Menu {
    title: n_!("Delete"),
    items: &[Some(&DELETE_POINTS), Some(&DELETE_SEGMENTS)],
};

/// The menus keys open over the canvas in Edit mode, with the actions opening them.
pub(crate) static MENUS: [(&ActionDef, &Menu); 3] = [
    (&HANDLES_MENU, &HANDLES),
    (&MERGE_MENU, &MERGE),
    (&DELETE_MENU, &DELETE),
];

/// How far apart, in document units (millimetres), points merged by distance lie at most.
const MERGE_DISTANCE: f64 = 0.1;

/// What an operation does to the selected points of a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    /// Gives them a kind of handles.
    Handles(HandleKind),
    /// Takes their handles away.
    RemoveHandles,
    /// Makes their subpaths of a spline.
    Spline(SplineKind),
    /// Closes or opens their subpaths.
    ToggleCyclic,
    /// Merges them.
    Merge(MergeAt),
    /// Deletes them.
    DeletePoints,
    /// Deletes the segments between them.
    DeleteSegments,
}

/// Where merged points go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MergeAt {
    /// The mean of the selected points.
    Center,
    /// The 2D cursor.
    Cursor,
    /// The active point.
    Active,
    /// Each group of points lying on one another, at its mean.
    Distance,
}

/// An operation of Edit mode: its action, and what it does to the selected points.
#[derive(Debug)]
pub(crate) struct PathEdit {
    action: &'static ActionDef,
    change: Change,
}

/// Edit mode's operations.
pub(crate) static OPERATIONS: [&dyn Operation; 16] = [
    &PathEdit {
        action: &CORNER_HANDLES,
        change: Change::Handles(HandleKind::Corner),
    },
    &PathEdit {
        action: &SMOOTH_HANDLES,
        change: Change::Handles(HandleKind::Smooth),
    },
    &PathEdit {
        action: &SYMMETRIC_HANDLES,
        change: Change::Handles(HandleKind::Symmetric),
    },
    &PathEdit {
        action: &AUTO_HANDLES,
        change: Change::Handles(HandleKind::Auto),
    },
    &PathEdit {
        action: &VECTOR_HANDLES,
        change: Change::Handles(HandleKind::Vector),
    },
    &PathEdit {
        action: &REMOVE_HANDLES,
        change: Change::RemoveHandles,
    },
    &PathEdit {
        action: &MAKE_BEZIER,
        change: Change::Spline(SplineKind::Bezier),
    },
    &PathEdit {
        action: &MAKE_POLY,
        change: Change::Spline(SplineKind::Poly),
    },
    &PathEdit {
        action: &MAKE_NURBS,
        change: Change::Spline(SplineKind::Nurbs),
    },
    &PathEdit {
        action: &TOGGLE_CYCLIC,
        change: Change::ToggleCyclic,
    },
    &PathEdit {
        action: &MERGE_AT_CENTER,
        change: Change::Merge(MergeAt::Center),
    },
    &PathEdit {
        action: &MERGE_AT_CURSOR,
        change: Change::Merge(MergeAt::Cursor),
    },
    &PathEdit {
        action: &MERGE_AT_ACTIVE,
        change: Change::Merge(MergeAt::Active),
    },
    &PathEdit {
        action: &MERGE_BY_DISTANCE,
        change: Change::Merge(MergeAt::Distance),
    },
    &PathEdit {
        action: &DELETE_POINTS,
        change: Change::DeletePoints,
    },
    &PathEdit {
        action: &DELETE_SEGMENTS,
        change: Change::DeleteSegments,
    },
];

/// Whether the anchor `anchor` of the subpath `subpath` has a part among `elements` (one
/// path's selected elements, sorted).
fn touched(elements: &[Element], subpath: usize, anchor: usize) -> bool {
    elements
        .binary_search_by(|element| {
            (element.subpath as usize, element.anchor as usize).cmp(&(subpath, anchor))
        })
        .is_ok()
}

/// The paths edited with selected elements.
fn touched_paths(session: &Session) -> impl Iterator<Item = NodeId> + '_ {
    let selection = session.selection();
    ops::edited_paths(session.document())
        .filter(move |&object| !selection.elements_of(object).is_empty())
}

/// Where the points with a selected part lie in the world.
fn touched_points(session: &Session) -> Vec<Point> {
    let document = session.document();
    let mut points = Vec::new();
    for object in touched_paths(session) {
        let (Some(path), elements) = (
            ops::path_of(document, object),
            session.selection().elements_of(object),
        ) else {
            continue;
        };
        let world = transforms::world(document.graph(), object);
        for (s, subpath) in path.subpaths.iter().enumerate() {
            for (a, anchor) in subpath.anchors.iter().enumerate() {
                if touched(elements, s, a) {
                    points.push(world * anchor.position);
                }
            }
        }
    }
    points
}

/// Where the active element's point lies in the world, when it is one of a path edited.
fn active_point(session: &Session) -> Option<Point> {
    let element = session.selection().active_element()?;
    let document = session.document();
    if !session.selection().contains(element.object) {
        return None;
    }
    let anchor = ops::path_of(document, element.object)?
        .subpaths
        .get(element.subpath as usize)?
        .anchors
        .get(element.anchor as usize)?;
    Some(transforms::world(document.graph(), element.object) * anchor.position)
}

/// How much `world` scales lengths, on average.
fn scale_of(world: Affine) -> f64 {
    let [a, b, c, d, _, _] = world.coefficients;
    (a * d - b * c).abs().sqrt()
}

impl PathEdit {
    /// Where the selected points merge in the world, for a merge at one point.
    fn target(&self, session: &Session) -> Option<Point> {
        match self.change {
            Change::Merge(MergeAt::Center) => {
                let points = touched_points(session);
                #[allow(clippy::cast_precision_loss, reason = "a selection's size")]
                let count = points.len() as f64;
                let sum = points
                    .iter()
                    .fold(Vector::ZERO, |sum, point| sum + (*point - Point::ORIGIN));
                (count > 0.0).then(|| Point::ORIGIN + sum / count)
            }
            Change::Merge(MergeAt::Cursor) => Some(session.context().cursor.position),
            Change::Merge(MergeAt::Active) => active_point(session),
            _ => None,
        }
    }

    /// The change to `path`, whose anchors `selected` has a part selected, placed in the world
    /// by `world`, merging at `target`; where its anchors went when they changed.
    fn edit(
        &self,
        path: &mut Path,
        selected: &dyn Fn(usize, usize) -> bool,
        world: Affine,
        target: Option<Point>,
    ) -> Option<Remap> {
        match self.change {
            Change::Handles(kind) => koebi_geom::set_handle_kind(path, selected, kind),
            Change::RemoveHandles => koebi_geom::remove_handles(path, selected),
            Change::Spline(kind) => return Some(koebi_geom::set_spline(path, selected, kind)),
            Change::ToggleCyclic => koebi_geom::toggle_cyclic(path, selected),
            Change::Merge(MergeAt::Distance) => {
                let scale = scale_of(world);
                if scale > 0.0 {
                    return Some(koebi_geom::merge_by_distance(
                        path,
                        selected,
                        MERGE_DISTANCE / scale,
                    ));
                }
            }
            Change::Merge(_) => {
                let local = world.inverse()?.apply(target?);
                let group = |s: usize, a: usize| selected(s, a).then_some(0);
                return Some(koebi_geom::merge(path, &group, &[local]));
            }
            Change::DeletePoints => return Some(koebi_geom::delete_points(path, selected)),
            Change::DeleteSegments => return Some(koebi_geom::delete_segments(path, selected)),
        }
        None
    }
}

/// Where `element` of a path went, now that the path is `path`: by `remap` when its anchors
/// changed, else where it was; `None` once its point or handle is gone.
fn moved(element: Element, path: &Path, remap: Option<&Remap>) -> Option<Element> {
    let (subpath, anchor) = (element.subpath as usize, element.anchor as usize);
    let (subpath, anchor) =
        remap.map_or(Some((subpath, anchor)), |remap| remap.get(subpath, anchor))?;
    let point = path.subpaths.get(subpath)?.anchors.get(anchor)?;
    if element.part != Part::Point && point.handle(element.part).is_none() {
        return None;
    }
    Some(Element {
        subpath: u32::try_from(subpath).ok()?,
        anchor: u32::try_from(anchor).ok()?,
        ..element
    })
}

impl Operation for PathEdit {
    fn action(&self) -> &'static ActionDef {
        self.action
    }

    fn poll(&self, session: &Session) -> bool {
        let able = session.owner().is_none() && session.mode() == Mode::Edit;
        able && match self.change {
            Change::Merge(MergeAt::Active) => session
                .selection()
                .active_element()
                .is_some_and(|element| touched_paths(session).any(|o| o == element.object)),
            _ => touched_paths(session).next().is_some(),
        }
    }

    fn run(&self, session: &mut Session) -> Outcome {
        let target = self.target(session);
        let document = session.document();
        let mut changes = Vec::new();
        for object in touched_paths(session) {
            let Some(original) = ops::path_of(document, object) else {
                continue;
            };
            let elements = session.selection().elements_of(object);
            let selected = |s: usize, a: usize| touched(elements, s, a);
            let world = transforms::world(document.graph(), object);
            let mut path = (**original).clone();
            let remap = self.edit(&mut path, &selected, world, target);
            if path != **original {
                changes.push((object, path, remap));
            }
        }
        if changes.is_empty() {
            return Outcome::Nothing;
        }
        let label = self.action.label;
        let ran = session.run(label, |document| {
            let mut selection = document.selection().clone();
            for (object, path, remap) in changes {
                selection.remap_elements(object, |element| moved(element, &path, remap.as_ref()));
                ops::reshape(document, object, Shape::Path(path))?;
            }
            document.select(selection, label);
            Ok::<(), OpError>(())
        });
        match ran {
            Ok(()) => Outcome::Done(None),
            Err(error) => {
                koebi_core::warn!("the points could not be edited: {error:?}");
                Outcome::Nothing
            }
        }
    }
}

#[cfg(test)]
mod tests;

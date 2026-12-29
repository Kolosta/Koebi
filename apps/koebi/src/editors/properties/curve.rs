//! The Curve panel of a Properties editor's Object tab ([`super`]): for a path object made by a
//! path node, the object it takes its path from, then the subpaths of its own points.
//!
//! - **The object** ([`picker::PATH`], ADR 0042): with one, the path object draws its path, and
//!   its own points are kept, unused: their rows give way, and Edit mode leaves the path object,
//!   whose points are the other object's, edited there. Choosing it, picking it with the
//!   eyedropper or clearing it is one undo step. A link driving it shows its source below, on a
//!   row whose square unlinks it ([`link::source_row`]).
//! - **What it acts on:** every subpath in Object mode. In Edit mode, the subpaths of the
//!   selected points; with no point selected, its rows dim.
//! - **What it shows:** the settings of the subpath of the active point in Edit mode, else of
//!   the first subpath it acts on; a NURBS's order up to its points' count, which evaluation
//!   draws no more than. A toggle the subpaths disagree on shows mixed, and a click sets it on
//!   them all; a subpath of one point is neither closed nor open.
//! - **Its rows:** the values first: the spline (Bézier, polyline, NURBS), a NURBS's order, and
//!   in Edit mode the weight of the selected points of NURBS subpaths. Then the toggles:
//!   cyclic, and a NURBS's endpoint and Bézier knots.
//! - **Each edit is one undo step**, a drag of the order or the weight one gesture. The
//!   selection follows the points as Edit mode's edits keep it ([`paths`]).

use koebi_core::Rect;
use koebi_doc::kinds::path_data;
use koebi_doc::ops::{self, OpError};
use koebi_doc::session::Element;
use koebi_doc::{Document, Mode, NodeId, SocketRef, transforms};
use koebi_geom::{MAX_ORDER, Path, Remap, Spline, SplineKind};
use koebi_i18n::{n_, tr};
use koebi_ui::{Checkbox, Dropdown, MenuItem, MenuState, NumberField, Ui, WidgetId};

use super::picker::{self, PickerState};
use crate::editors::fields::Edits;
use crate::editors::inputs::link;
use crate::editors::panels::group;
use crate::editors::picking::Picking;
use crate::editors::placement::Editing;
use crate::operations::edit::paths::{self, touched};

/// The ids of the Curve panel's parts, under its own.
pub(super) mod ids {
    /// The spline's dropdown.
    pub(in super::super) const SPLINE: u64 = 0;
    /// A NURBS's order.
    pub(in super::super) const ORDER: u64 = 1;
    /// The selected points' weight.
    pub(in super::super) const WEIGHT: u64 = 2;
    /// The cyclic toggle.
    pub(in super::super) const CYCLIC: u64 = 3;
    /// A NURBS's endpoint knots.
    pub(in super::super) const ENDPOINT: u64 = 4;
    /// A NURBS's Bézier knots.
    pub(in super::super) const BEZIER: u64 = 5;
    /// The object it takes its path from.
    pub(in super::super) const OBJECT: u64 = 6;
}

/// The splines the dropdown lists, with their names.
const SPLINES: [(SplineKind, &str); 3] = [
    (SplineKind::Bezier, n_!("Bézier")),
    (SplineKind::Poly, n_!("Polyline")),
    (SplineKind::Nurbs, n_!("NURBS")),
];

/// The weights a field sets, from a point that hardly pulls to one that pulls hard.
const WEIGHTS: (f64, f64) = (0.001, 100.0);

/// What the panel acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope {
    /// Every subpath (Object mode).
    All,
    /// The subpaths of the selected points (Edit mode).
    Selected,
}

impl Scope {
    /// What the panel acts on of `object` in `document`.
    fn of(document: &Document, object: NodeId) -> Self {
        if document.mode() == Mode::Edit && document.selection().contains(object) {
            Self::Selected
        } else {
            Self::All
        }
    }

    /// Whether it holds the anchor `anchor` of subpath `subpath`, `elements` the path's
    /// selected elements.
    fn holds(self, elements: &[Element], subpath: usize, anchor: usize) -> bool {
        self == Self::All || touched(elements, subpath, anchor)
    }
}

/// Whether some of the subpaths acted on hold a flag, and some do not.
#[derive(Clone, Copy, Debug, Default)]
struct Flag {
    on: bool,
    off: bool,
}

impl Flag {
    /// Whether any subpath counted.
    const fn any(self) -> bool {
        self.on || self.off
    }

    fn add(&mut self, on: bool) {
        self.on |= on;
        self.off |= !on;
    }

    /// The checkbox's state: on when all are, mixed when they disagree.
    const fn shown(self) -> (bool, bool) {
        (self.on && !self.off, self.on && self.off)
    }
}

/// What the subpaths acted on hold, as the panel shows it.
#[derive(Debug, Default)]
struct Summary {
    /// The subpath whose settings show.
    shown: usize,
    /// Whether the panel acts on any subpath.
    acting: bool,
    /// Closed ones and open ones, of two anchors or more: one anchor is neither.
    cyclic: Flag,
    /// NURBS ones with endpoint knots and without.
    endpoint: Flag,
    /// NURBS ones with Bézier knots and without.
    bezier: Flag,
    /// The weight of the active point, else of the first selected one, of a NURBS subpath
    /// (Edit mode).
    weight: Option<f64>,
}

impl Summary {
    /// What `path`'s subpaths acted on by `scope` hold, `elements` its selected elements
    /// (sorted) and `active` the active one when it is of this path.
    fn of(path: &Path, scope: Scope, elements: &[Element], active: Option<Element>) -> Self {
        let mut summary = Self::default();
        let mut first = None;
        held(path, scope, elements, |s, first_held| {
            let subpath = &path.subpaths[s];
            first.get_or_insert(s);
            if subpath.anchors.len() > 1 {
                summary.cyclic.add(subpath.closed);
            }
            if let Spline::Nurbs { knots, .. } = subpath.spline {
                summary.endpoint.add(knots.endpoint);
                summary.bezier.add(knots.bezier);
                if scope == Scope::Selected && summary.weight.is_none() {
                    summary.weight = Some(subpath.anchors[first_held].weight);
                }
            }
        });
        summary.acting = first.is_some();
        summary.shown = first.unwrap_or(0);
        // In Edit mode, the active point's subpath shows, and its weight.
        if scope == Scope::Selected
            && let Some(active) = active
            && let Some(subpath) = path.subpaths.get(active.subpath as usize)
            && let Some(anchor) = subpath.anchors.get(active.anchor as usize)
        {
            summary.shown = active.subpath as usize;
            if matches!(subpath.spline, Spline::Nurbs { .. }) {
                summary.weight = Some(anchor.weight);
            }
        }
        summary
    }
}

/// Calls `each` with the index of every subpath of `path` that `scope` acts on, and its first
/// anchor acted on: every subpath with an anchor, or those of the selected `elements` (sorted
/// by subpath and anchor), in the time it takes to go through them.
fn held(path: &Path, scope: Scope, elements: &[Element], mut each: impl FnMut(usize, usize)) {
    match scope {
        Scope::All => {
            for (s, subpath) in path.subpaths.iter().enumerate() {
                if !subpath.anchors.is_empty() {
                    each(s, 0);
                }
            }
        }
        Scope::Selected => {
            let mut last = None;
            for element in elements {
                let (s, a) = (element.subpath as usize, element.anchor as usize);
                let there = path
                    .subpaths
                    .get(s)
                    .is_some_and(|sub| a < sub.anchors.len());
                if there && last != Some(s) {
                    last = Some(s);
                    each(s, a);
                }
            }
        }
    }
}

/// Reshapes `object`'s path in `document` by `edit`, which changes the subpaths `scope` acts
/// on (by subpath and anchor index) and says where the anchors went when they moved. A path
/// left as it was changes nothing.
fn reshaped(
    document: &mut Document,
    object: NodeId,
    scope: Scope,
    edit: impl FnOnce(&mut Path, &dyn Fn(usize, usize) -> bool) -> Option<Remap>,
) -> Result<(), OpError> {
    let original = ops::path_of(document, object).ok_or(OpError::WrongKind(object))?;
    let mut path = (**original).clone();
    let elements = document.selection().elements_of(object);
    let remap = edit(&mut path, &|s, a| scope.holds(elements, s, a));
    if path == **original {
        return Ok(());
    }
    paths::reshape(document, object, path, remap.as_ref())
}

/// The content of the Curve panel in `rect` for the path object `object`, its menus opening
/// inside `window` (the spline's kept in `spline`, the object's in `picker`, beside the
/// eyedropper's session), editing it through `editing`: its height. Nothing shows for an
/// object of no path node, and only the object's row for one taking another object's path.
pub(super) fn curve(
    ui: &mut Ui<'_>,
    (id, rect, window): (WidgetId, Rect, Rect),
    editing: &mut Editing<'_>,
    (spline, picker, picking): (&mut MenuState, &mut PickerState, &mut Picking),
    object: NodeId,
) -> f32 {
    let mut rows = group(ui, rect);
    if ops::path_data_of(editing.session.document(), object).is_none() {
        return rows.height();
    }
    // The object it takes its path from.
    let row = (id.with(ids::OBJECT), &mut rows, window);
    let read = (object, &picker::PATH);
    if let Some(chosen) = picker::row(ui, row, editing, read, (picker, picking)) {
        Edits::once(editing.session, picker::PATH.step, |document| {
            (picker::PATH.set)(document, object, chosen.object())
        });
    }
    // Where a link driving it comes from.
    let document = editing.session.document();
    if let Some(node) = ops::path_data_of(document, object) {
        let input = SocketRef::new(node, path_data::OBJECT.index());
        if transforms::is_driven(document.graph(), input) {
            link::source_row(ui, &mut rows, editing, (id.with(ids::OBJECT), input));
        }
    }
    let document = editing.session.document();
    let Some(path) = ops::path_of(document, object) else {
        return rows.height();
    };
    rows.start_group();
    let scope = Scope::of(document, object);
    let selection = document.selection();
    let active = (selection.active_element()).filter(|element| element.object == object);
    let summary = Summary::of(path, scope, selection.elements_of(object), active);
    let Some(shown) = path.subpaths.get(summary.shown) else {
        return rows.height();
    };
    // Orders up to its control points' count: evaluation draws no more.
    let most =
        u8::try_from(shown.anchors.len()).map_or(MAX_ORDER, |count| count.clamp(2, MAX_ORDER));
    let shown = shown.spline;
    // Another gesture holds the document: the fields wait for it, the other controls for any.
    let enabled = summary.acting && editing.session.may_edit(editing.owner);
    let idle = summary.acting && editing.session.owner().is_none();
    // Nothing to act on: the labels dim with the controls.
    rows.set_enabled(summary.acting);
    // The spline.
    let kind = shown.kind();
    let items = SPLINES.map(|(each, name)| MenuItem::action(tr(name)).selected(each == kind));
    let label = SPLINES
        .iter()
        .find(|choice| choice.0 == kind)
        .map_or("", |choice| tr(choice.1));
    let at = rows.row(ui, tr("Spline"));
    if let Some(choice) = Dropdown::new(id.with(ids::SPLINE), spline, &items)
        .label(label)
        .enabled(idle)
        .show(ui, at, window)
        && let Some(&(chosen, _)) = SPLINES.get(choice.index())
    {
        Edits::once(editing.session, n_!("Spline"), |document| {
            reshaped(document, object, scope, |path, selected| {
                Some(koebi_geom::set_spline(path, selected, chosen))
            })
        });
    }
    if let Spline::Nurbs { order, .. } = shown {
        // A NURBS's order.
        let mut value = order;
        let at = rows.row(ui, tr("Order"));
        let response = NumberField::new(id.with(ids::ORDER), &mut value)
            .range(2, most)
            .enabled(enabled)
            .show(ui, at);
        editing.edits.answer(
            editing.session,
            editing.owner,
            id.with(ids::ORDER),
            n_!("Order"),
            response,
            |document| {
                reshaped(document, object, scope, |path, selected| {
                    koebi_geom::set_nurbs(path, selected, &|order, _| *order = value);
                    None
                })
            },
        );
        // The selected points' weight.
        if let Some(weight) = summary.weight {
            let mut value = weight;
            let at = rows.row(ui, tr("Weight"));
            let response = NumberField::new(id.with(ids::WEIGHT), &mut value)
                .range(WEIGHTS.0, WEIGHTS.1)
                .decimals(3)
                .enabled(enabled)
                .show(ui, at);
            editing.edits.answer(
                editing.session,
                editing.owner,
                id.with(ids::WEIGHT),
                n_!("Weight"),
                response,
                |document| {
                    reshaped(document, object, scope, |path, selected| {
                        koebi_geom::set_weight(path, selected, value);
                        None
                    })
                },
            );
        }
    }
    // The toggles, across the panel.
    rows.start_group();
    let (closed, mixed) = summary.cyclic.shown();
    let mut cyclic = closed;
    let response = Checkbox::new(id.with(ids::CYCLIC), &mut cyclic)
        .label(tr("Cyclic"))
        .mixed(mixed)
        .enabled(idle && summary.cyclic.any())
        .show(ui, rows.wide_row());
    if response.changed {
        Edits::once(editing.session, n_!("Cyclic"), |document| {
            reshaped(document, object, scope, |path, selected| {
                koebi_geom::set_cyclic(path, selected, cyclic);
                None
            })
        });
    }
    if matches!(shown, Spline::Nurbs { .. }) {
        for (part, flag, name) in [
            (ids::ENDPOINT, summary.endpoint, n_!("Endpoint")),
            (ids::BEZIER, summary.bezier, n_!("Bézier")),
        ] {
            let (on, mixed) = flag.shown();
            let mut value = on;
            let response = Checkbox::new(id.with(part), &mut value)
                .label(tr(name))
                .mixed(mixed)
                .enabled(idle)
                .show(ui, rows.wide_row());
            if response.changed {
                Edits::once(editing.session, name, |document| {
                    reshaped(document, object, scope, |path, selected| {
                        koebi_geom::set_nurbs(path, selected, &|_, knots| {
                            if part == ids::ENDPOINT {
                                knots.endpoint = value;
                            } else {
                                knots.bezier = value;
                            }
                        });
                        None
                    })
                });
            }
        }
    }
    rows.height()
}

//! Where a curve drawn with the pen, by hand or across a box goes ([ADR 0032]): its [`Host`].
//!
//! - **Object mode:** a new path object on the active page, in the style new objects take,
//!   located at the first point while it is drawn. Kept, its origin moves to the middle of its
//!   bounds, and it is selected alone and active.
//! - **Edit mode:** the path edited, as Carto drew into the object edited. A curve started on a
//!   point of a path edited goes on from it when the point is an open end of its subpath (the
//!   subpath's spline drawing on), and branches from it through a junction otherwise
//!   ([`koebi_geom::Junction`]); started elsewhere, it is a new subpath of the active path
//!   edited. Kept, its last point is selected alone and active, for the next curve to go on
//!   from it.
//! - **Either way** the curve is the document's geometry from the first press on, changed
//!   within the viewport's gesture ([`Host::show`]); the gesture is the undo step, and Escape
//!   puts the path back as it was.
//!
//! [ADR 0032]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0032-editing-across-editors.md

use std::sync::Arc;

use koebi_doc::ops::{self, OpError, Shape};
use koebi_doc::session::{DefaultStyle, Element, Part};
use koebi_doc::{Mode, NodeId, Session, transforms};
use koebi_geom::{Affine, Anchor, Path, Point, Spline, Subpath};
use koebi_workspace::EditorId;

use super::{CanvasInput, owner};

/// Where a curve being drawn goes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Host {
    /// The path object drawn into.
    object: NodeId,
    target: Target,
}

/// A new object, or a path edited.
#[derive(Clone, Debug, PartialEq)]
enum Target {
    /// A new path object, located at `origin` while it is drawn.
    Object { origin: Point },
    /// A path edited: its path when the drawing began, its world placement and the world into
    /// its space, and how the curve joins it.
    Path {
        base: Arc<Path>,
        world: Affine,
        to_local: Affine,
        join: Join,
    },
}

/// How a curve drawn into a path edited joins it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Join {
    /// As new subpaths.
    Apart,
    /// Going on from an open end of subpath `subpath`: its first anchor when `start`, else its
    /// last.
    End { subpath: usize, start: bool },
    /// As a branch from the anchor `from` (subpath and anchor index).
    Branch { from: (usize, usize) },
}

/// What a click near a point closes the curve onto.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Closure {
    /// Its first point, once it has three.
    First,
    /// This anchor (document units, the way the curve is drawn): the other end of the subpath
    /// it goes on, `before` points of the subpath coming before the curve's own.
    Onto { anchor: Anchor, before: usize },
    /// Nothing: a branch stays open.
    Never,
}

impl Host {
    /// Opens the viewport's gesture `label` for a curve starting at `point` (document units),
    /// or from the point `from` of a path edited; returns where it goes and its first anchor
    /// (document units, the way the curve is drawn). In Object mode, a new path object of that
    /// one point, drawn as `spline` says, in `style`; in Edit mode, the path edited, `from`'s
    /// or the active one. `None` when another editor's gesture keeps the document as it is,
    /// or there is nowhere to draw.
    pub(crate) fn begin(
        canvas: &mut CanvasInput<'_>,
        label: &'static str,
        (point, from): (Point, Option<Element>),
        style: &DefaultStyle,
        spline: Spline,
    ) -> Option<(Self, Anchor)> {
        if canvas.session.mode() == Mode::Edit {
            return Self::begin_edited(canvas.session, canvas.editor, label, (point, from));
        }
        let editor = owner(canvas.editor);
        canvas.session.begin(editor, label).ok()?;
        let Some(document) = canvas.session.gesture(editor) else {
            canvas.session.cancel(editor);
            return None;
        };
        let first = Anchor::corner(point);
        let path = Path {
            subpaths: vec![Subpath {
                anchors: vec![Anchor::corner(Point::ORIGIN)],
                closed: false,
                spline,
            }],
        };
        let added = ops::active_page(document)
            .and_then(|page| ops::page_stack(document, page))
            .ok_or(OpError::Customized("the document has no page"))
            .and_then(|stack| ops::add_styled_shape(document, stack, Shape::Path(path), style))
            .and_then(|object| {
                ops::set_location(document, object, point - Point::ORIGIN).map(|()| object)
            });
        match added {
            Ok(object) => {
                let target = Target::Object { origin: point };
                Some((Self { object, target }, first))
            }
            Err(error) => {
                koebi_core::warn!("could not start a curve: {error:?}");
                canvas.session.cancel(editor);
                None
            }
        }
    }

    /// [`Self::begin`] in Edit mode.
    fn begin_edited(
        session: &mut Session,
        editor: EditorId,
        label: &'static str,
        (point, from): (Point, Option<Element>),
    ) -> Option<(Self, Anchor)> {
        let document = session.document();
        let object = if let Some(from) = from {
            from.object
        } else {
            let active = session.selection().active();
            ops::edited_paths(document)
                .find(|&object| Some(object) == active)
                .or_else(|| ops::edited_paths(document).next())?
        };
        let base = Arc::clone(ops::path_of(document, object)?);
        let world = transforms::world(document.graph(), object);
        let to_local = world.inverse()?;
        let (join, first) = match from {
            None => (Join::Apart, Anchor::corner(point)),
            Some(from) => {
                let at = (from.subpath as usize, from.anchor as usize);
                let subpath = base.subpaths.get(at.0)?;
                let anchor = mapped(world, *subpath.anchors.get(at.1)?);
                let last = subpath.anchors.len() - 1;
                match (subpath.closed, at.1) {
                    (false, a) if a == last => {
                        let start = false;
                        (
                            Join::End {
                                subpath: at.0,
                                start,
                            },
                            anchor,
                        )
                    }
                    (false, 0) => {
                        let start = true;
                        (
                            Join::End {
                                subpath: at.0,
                                start,
                            },
                            reversed(anchor),
                        )
                    }
                    _ => (Join::Branch { from: at }, Anchor::corner(anchor.position)),
                }
            }
        };
        session.begin(owner(editor), label).ok()?;
        let target = Target::Path {
            base,
            world,
            to_local,
            join,
        };
        Some((Self { object, target }, first))
    }

    /// The path object drawn into.
    pub(crate) const fn object(&self) -> NodeId {
        self.object
    }

    /// What a click near a point closes the curve onto.
    pub(crate) fn closure(&self) -> Closure {
        let Target::Path {
            base, world, join, ..
        } = &self.target
        else {
            return Closure::First;
        };
        match *join {
            Join::Apart => Closure::First,
            Join::Branch { .. } => Closure::Never,
            Join::End { subpath, start } => {
                let anchors = &base.subpaths[subpath].anchors;
                let other = if start {
                    anchors
                        .last()
                        .map(|&anchor| reversed(mapped(*world, anchor)))
                } else {
                    anchors.first().map(|&anchor| mapped(*world, anchor))
                };
                other.map_or(Closure::Never, |anchor| Closure::Onto {
                    anchor,
                    before: anchors.len() - 1,
                })
            }
        }
    }

    /// Shows the curve `drawn` (document units, the way it is drawn) in the path object,
    /// within the viewport's gesture.
    pub(crate) fn show(&self, session: &mut Session, editor: EditorId, drawn: &Path) {
        let Some(document) = session.gesture(owner(editor)) else {
            return;
        };
        if let Err(error) = ops::reshape(document, self.object, Shape::Path(self.path(drawn))) {
            koebi_core::warn!("the curve drawn could not change: {error:?}");
        }
    }

    /// Keeps the curve `drawn` (document units) and ends the viewport's gesture, as one step
    /// with its drawing: a new object centered on its bounds and selected alone and active; in
    /// a path edited, its last point selected alone and active.
    pub(crate) fn keep(&self, session: &mut Session, editor: EditorId, drawn: &Path) {
        let gesture = owner(editor);
        let Some(document) = session.gesture(gesture) else {
            return;
        };
        let kept = match &self.target {
            Target::Object { .. } => {
                let middle = drawn.contours().bounds().center();
                let path = placed(drawn, middle);
                ops::reshape(document, self.object, Shape::Path(path))
                    .and_then(|()| ops::set_location(document, self.object, middle - Point::ORIGIN))
            }
            Target::Path { .. } => {
                ops::reshape(document, self.object, Shape::Path(self.path(drawn)))
            }
        };
        if let Err(error) = kept {
            koebi_core::warn!("could not keep the curve drawn: {error:?}");
        }
        let mut selection = session.selection().clone();
        match &self.target {
            Target::Object { .. } => {
                selection.clear();
                selection.select(self.object);
            }
            Target::Path { .. } => {
                selection.clear_elements();
                if let Some(last) = self.last_point(drawn) {
                    selection.select_element(last);
                    selection.set_active_element(Some(last));
                }
            }
        }
        if session.select(gesture, selection).is_err() {
            koebi_core::debug!("the curve drawn waits for another editor's change");
        }
        session.commit(gesture);
    }

    /// The path object's path with the curve `drawn` (document units) in it: for a path
    /// edited, its first subpath joined as the curve joins, any other apart.
    fn path(&self, drawn: &Path) -> Path {
        let (base, to_local, join) = match &self.target {
            Target::Object { origin } => return placed(drawn, *origin),
            Target::Path {
                base,
                to_local,
                join,
                ..
            } => (base, *to_local, *join),
        };
        let mut path = Path::clone(base);
        let local = |subpath: &Subpath| -> Vec<Anchor> {
            let anchor = |&anchor| Anchor {
                junction: None,
                ..mapped(to_local, anchor)
            };
            subpath.anchors.iter().map(anchor).collect()
        };
        let mut drawn = drawn.subpaths.iter();
        if let Some(first) = drawn.next() {
            let mut anchors = local(first);
            match join {
                Join::Apart => path.subpaths.push(Subpath {
                    anchors,
                    closed: first.closed,
                    spline: first.spline,
                }),
                Join::Branch { from } => {
                    let junction = path.subpaths[from.0].anchors[from.1]
                        .junction
                        .unwrap_or_else(|| path.new_junction());
                    path.subpaths[from.0].anchors[from.1].junction = Some(junction);
                    if let Some(start) = anchors.first_mut() {
                        start.junction = Some(junction);
                    }
                    path.subpaths.push(Subpath {
                        anchors,
                        closed: false,
                        spline: first.spline,
                    });
                }
                Join::End { subpath, start } => {
                    let target = &mut path.subpaths[subpath];
                    let count = target.anchors.len();
                    let (end, replaced) = if start {
                        anchors.reverse();
                        anchors.iter_mut().for_each(swap_handles);
                        (anchors.len().saturating_sub(1), 0..1)
                    } else {
                        (0, count - 1..count)
                    };
                    // The end gone on from is the curve's first point: it keeps its junction.
                    if let Some(end) = anchors.get_mut(end) {
                        end.junction = target.anchors[replaced.start].junction;
                    }
                    target.anchors.splice(replaced, anchors);
                    target.closed = first.closed;
                }
            }
        }
        for subpath in drawn {
            path.subpaths.push(Subpath {
                anchors: local(subpath),
                closed: subpath.closed,
                spline: subpath.spline,
            });
        }
        path.settle();
        path
    }

    /// The last point of the curve `drawn`, once kept, as an element of the path edited.
    fn last_point(&self, drawn: &Path) -> Option<Element> {
        let Target::Path { base, join, .. } = &self.target else {
            return None;
        };
        let last = drawn.subpaths.last()?.anchors.len().checked_sub(1)?;
        let count = drawn.subpaths.len();
        let (subpath, anchor) = match *join {
            Join::End { subpath, start } if count == 1 => {
                let anchor = if start {
                    0
                } else {
                    base.subpaths[subpath].anchors.len() - 1 + last
                };
                (subpath, anchor)
            }
            // The first subpath joined to the end, the others after the base's.
            Join::End { .. } => (base.subpaths.len() + count - 2, last),
            Join::Apart | Join::Branch { .. } => (base.subpaths.len() + count - 1, last),
        };
        Some(Element {
            object: self.object,
            subpath: u32::try_from(subpath).ok()?,
            anchor: u32::try_from(anchor).ok()?,
            part: Part::Point,
        })
    }
}

/// `path` (document units) relative to `origin`.
pub(crate) fn placed(path: &Path, origin: Point) -> Path {
    let mut placed = path.clone();
    for anchor in placed
        .subpaths
        .iter_mut()
        .flat_map(|subpath| &mut subpath.anchors)
    {
        anchor.position = Point::ORIGIN + (anchor.position - origin);
    }
    placed
}

/// `anchor` mapped by `affine`: its point, and its handles by the linear part.
fn mapped(affine: Affine, anchor: Anchor) -> Anchor {
    Anchor {
        position: affine.apply(anchor.position),
        handle_in: anchor.handle_in.map(|handle| affine.apply_vector(handle)),
        handle_out: anchor.handle_out.map(|handle| affine.apply_vector(handle)),
        ..anchor
    }
}

/// `anchor` the other way along its subpath: its handles swapped.
fn reversed(mut anchor: Anchor) -> Anchor {
    swap_handles(&mut anchor);
    anchor
}

/// Swaps the handles of `anchor`.
fn swap_handles(anchor: &mut Anchor) {
    core::mem::swap(&mut anchor.handle_in, &mut anchor.handle_out);
}

#[cfg(test)]
mod tests;

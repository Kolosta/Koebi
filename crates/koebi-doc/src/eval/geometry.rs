//! The geometry nodes ([`super`]): sources (a path, a rectangle, an ellipse, a polygon) and the
//! modifiers of a geometry chain (a transform, a boolean, an offset), and the nodes that move
//! geometry (translate, rotate, scale), as the contours they give from their inputs.

use std::sync::Arc;

use koebi_geom::{
    Affine, Anchor, BooleanOp, Contours, FillRule, Join, Path, Point, Rect, Spline, Subpath,
    Transform, Vector,
};

use super::{Context, Evaluator, Out};
use crate::document::Document;
use crate::graph::{NodeId, Settings};
use crate::kinds::{
    boolean, ellipse, offset, path_data, polygon, rectangle, rotate_geometry, scale_geometry,
    transform_geometry, translate_geometry,
};
use crate::value::StrokeJoin;

impl Evaluator {
    /// The path that shape node `node` of `doc` (a rectangle, an ellipse or a polygon) draws,
    /// from its inputs, those that links drive included. `None` for another node.
    pub(crate) fn shape_path(&mut self, doc: &Document, node: NodeId) -> Option<Path> {
        let context = self.sync(doc);
        let id = doc.graph().node(node)?.kind().id();
        self.shape(&context, node, id)
    }

    /// The path of shape node `node`, of kind `id`: what evaluation draws, and what the node is
    /// replaced by to edit its points. `None` for a node that is no shape.
    fn shape(&mut self, context: &Context<'_>, node: NodeId, id: &str) -> Option<Path> {
        let float = |this: &mut Self, index: usize, default: f64| {
            this.value::<f64>(context, node, index).unwrap_or(default)
        };
        let vector = |this: &mut Self, index: usize, default: Vector| {
            this.value::<Vector>(context, node, index)
                .unwrap_or(default)
        };
        if id == rectangle::KIND.id {
            let size = vector(self, rectangle::SIZE.index(), Vector::new(100.0, 100.0));
            let radius = float(self, rectangle::CORNER_RADIUS.index(), 0.0);
            return Some(rounded_rectangle(size, radius));
        }
        if id == ellipse::KIND.id {
            let radii = vector(self, ellipse::RADII.index(), Vector::new(50.0, 50.0));
            let exact = self
                .value::<bool>(context, node, ellipse::EXACT.index())
                .unwrap_or(false);
            return Some(if exact {
                Path::exact_ellipse(Point::ORIGIN, radii)
            } else {
                Path::ellipse(Point::ORIGIN, radii)
            });
        }
        if id == polygon::KIND.id {
            let radius = float(self, polygon::RADIUS.index(), 50.0);
            let sides = self
                .value::<i64>(context, node, polygon::SIDES.index())
                .unwrap_or(6);
            let rotation = float(self, polygon::ROTATION.index(), 0.0);
            let sides = usize::try_from(sides.clamp(3, 1024)).unwrap_or(3);
            return Some(Path::polygon(Point::ORIGIN, radius, sides, rotation));
        }
        None
    }

    /// What geometry node `node`, of kind `id`, gives from its inputs, unmuted. `None` for a
    /// node that is no geometry node.
    pub(super) fn geometry_value(
        &mut self,
        context: &Context<'_>,
        node: NodeId,
        id: &str,
    ) -> Option<Out> {
        let current = context.graph().node(node)?;
        let float = |this: &mut Self, index: usize, default: f64| {
            this.value::<f64>(context, node, index).unwrap_or(default)
        };
        if let Some(path) = self.shape(context, node, id) {
            return Some(Out::Geometry(Arc::new(path.contours())));
        }
        if id == path_data::KIND.id {
            // The object it refers to gives its path, in its own space (ADR 0042).
            if let Out::Object(referred) = self.input(context, node, path_data::OBJECT.index()) {
                let local = referred.geometry(crate::value::ObjectSpace::Local);
                return Some(Out::Geometry(Arc::clone(local)));
            }
            return Some(Out::Geometry(Arc::new(match &current.settings {
                Settings::Path(path) => path.contours(),
                _ => Contours::default(),
            })));
        }
        if let Some(affine) = self.moving(context, node, id) {
            // Every node moving geometry takes it first.
            let geometry = self.input(context, node, MOVED);
            return Some(match geometry {
                Out::Geometry(contours) => Out::Geometry(Arc::new(contours.transformed(affine))),
                _ => Out::None,
            });
        }
        if id == boolean::KIND.id {
            let Out::Geometry(geometry) = self.input(context, node, boolean::GEOMETRY.index())
            else {
                return Some(Out::None);
            };
            let Out::Geometry(operand) = self.input(context, node, boolean::OPERAND.index()) else {
                return Some(Out::Geometry(geometry));
            };
            let space = self
                .value::<Affine>(context, node, boolean::SPACE.index())
                .unwrap_or(Affine::IDENTITY);
            // A space that flattens the geometry has no inside to read the operand in.
            let Some(into) = space.inverse() else {
                return Some(Out::Geometry(geometry));
            };
            let op = self
                .value::<BooleanOp>(context, node, boolean::OPERATION.index())
                .unwrap_or(BooleanOp::Subtract);
            let rule = self
                .value::<FillRule>(context, node, boolean::RULE.index())
                .unwrap_or_default();
            let operand = operand.transformed(into);
            return Some(Out::Geometry(Arc::new(koebi_geom::boolean(
                &geometry, rule, &operand, rule, op,
            ))));
        }
        if id == offset::KIND.id {
            let Out::Geometry(geometry) = self.input(context, node, offset::GEOMETRY.index())
            else {
                return Some(Out::None);
            };
            let distance = float(self, offset::DISTANCE.index(), 5.0);
            let join = match self
                .value::<StrokeJoin>(context, node, offset::JOIN.index())
                .unwrap_or(StrokeJoin::Round)
            {
                StrokeJoin::Miter => Join::Miter {
                    limit: float(self, offset::MITER_LIMIT.index(), 4.0).max(1.0),
                },
                StrokeJoin::Round => Join::Round,
                StrokeJoin::Bevel => Join::Bevel,
            };
            let rule = self
                .value::<FillRule>(context, node, offset::RULE.index())
                .unwrap_or_default();
            return Some(Out::Geometry(Arc::new(koebi_geom::offset_region(
                &geometry,
                rule,
                distance,
                join,
                self.tolerance,
            ))));
        }
        None
    }

    /// What node `node`, of the kind `id` names, moves the geometry it takes by: a Transform,
    /// Translate, Rotate or Scale geometry's affine from its inputs. `None` for another kind.
    fn moving(&mut self, context: &Context<'_>, node: NodeId, id: &str) -> Option<Affine> {
        let float = |this: &mut Self, index: usize, default: f64| {
            this.value::<f64>(context, node, index).unwrap_or(default)
        };
        let vector = |this: &mut Self, index: usize, default: Vector| {
            this.value::<Vector>(context, node, index)
                .unwrap_or(default)
        };
        let one = Vector::new(1.0, 1.0);
        if id == transform_geometry::KIND.id {
            use transform_geometry::{PIVOT, ROTATION, SCALE, TRANSFORM, TRANSLATION};
            let own = Transform {
                location: vector(self, TRANSLATION.index(), Vector::ZERO),
                rotation: float(self, ROTATION.index(), 0.0),
                scale: vector(self, SCALE.index(), one),
            };
            let pivot = vector(self, PIVOT.index(), Vector::ZERO);
            let transform = (self.value::<Affine>(context, node, TRANSFORM.index()))
                .unwrap_or(Affine::IDENTITY);
            return Some(transform_geometry::affine(own, pivot, transform));
        }
        if id == translate_geometry::KIND.id {
            let index = translate_geometry::TRANSLATION.index();
            return Some(translate_geometry::affine(vector(
                self,
                index,
                Vector::ZERO,
            )));
        }
        if id == rotate_geometry::KIND.id {
            let angle = float(self, rotate_geometry::ANGLE.index(), 0.0);
            let pivot = vector(self, rotate_geometry::PIVOT.index(), Vector::ZERO);
            return Some(rotate_geometry::affine(angle, pivot));
        }
        if id == scale_geometry::KIND.id {
            let scale = vector(self, scale_geometry::SCALE.index(), one);
            let pivot = vector(self, scale_geometry::PIVOT.index(), Vector::ZERO);
            return Some(scale_geometry::affine(scale, pivot));
        }
        None
    }
}

/// The input every node moving geometry takes it by: the first, for each of them.
const MOVED: usize = 0;
const _: () = assert!(
    transform_geometry::GEOMETRY.index() == MOVED
        && translate_geometry::GEOMETRY.index() == MOVED
        && rotate_geometry::GEOMETRY.index() == MOVED
        && scale_geometry::GEOMETRY.index() == MOVED
);

/// A rectangle of `size` centered on the origin, its corners rounded by `radius` (quarter
/// circles as cubics, as the editable ellipse's).
fn rounded_rectangle(size: Vector, radius: f64) -> Path {
    let (half_w, half_h) = (size.x.abs() * 0.5, size.y.abs() * 0.5);
    let bounds = Rect::new(Point::new(-half_w, -half_h), Point::new(half_w, half_h));
    let radius = radius.clamp(0.0, half_w.min(half_h));
    if radius <= 0.0 {
        return Path::rectangle(bounds);
    }
    // The handle of a quarter circle as a cubic.
    let handle = radius * 0.552_284_749_830_793_4;
    let corner = |x: f64, y: f64, handle_in: Vector, handle_out: Vector| Anchor {
        handle_in: Some(handle_in),
        handle_out: Some(handle_out),
        ..Anchor::corner(Point::new(x, y))
    };
    let (left, right, top, bottom) = (-half_w, half_w, -half_h, half_h);
    let anchors = vec![
        corner(left + radius, top, Vector::new(-handle, 0.0), Vector::ZERO),
        corner(right - radius, top, Vector::ZERO, Vector::new(handle, 0.0)),
        corner(right, top + radius, Vector::new(0.0, -handle), Vector::ZERO),
        corner(
            right,
            bottom - radius,
            Vector::ZERO,
            Vector::new(0.0, handle),
        ),
        corner(
            right - radius,
            bottom,
            Vector::new(handle, 0.0),
            Vector::ZERO,
        ),
        corner(
            left + radius,
            bottom,
            Vector::ZERO,
            Vector::new(-handle, 0.0),
        ),
        corner(
            left,
            bottom - radius,
            Vector::new(0.0, handle),
            Vector::ZERO,
        ),
        corner(left, top + radius, Vector::ZERO, Vector::new(0.0, -handle)),
    ];
    Path {
        subpaths: vec![Subpath {
            anchors,
            closed: true,
            spline: Spline::Bezier,
        }],
    }
}

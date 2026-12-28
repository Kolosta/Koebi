//! [`Path`]: what the user draws and edits: subpaths of anchors with handles, as Bézier, NURBS
//! or polyline splines, closed or open.
//!
//! A path is the editable form. [`Path::contours`] turns it into [`Contours`]: the segments
//! measures, hit tests and the renderer read. The conversion allocates and is done once per
//! edit; what reads contours does not allocate.

use core::num::NonZeroU32;

use crate::contour::{Contour, Contours};
use crate::nurbs::{self, NurbsKnots};
use crate::{Affine, Point, Rect, Segment, Vector};

/// How an anchor's two handles relate: three kinds the person shapes, and two whose handles the
/// neighbouring anchors set whenever an edit moves them ([`Path::settle`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum HandleKind {
    /// Independent handles: a sharp corner is possible.
    #[default]
    Corner,
    /// Handles kept on one line through the anchor, each with its own length.
    Smooth,
    /// Handles kept on one line, of equal length.
    Symmetric,
    /// Handles set from the neighbours, on one line along the curve: it passes through the
    /// anchor smoothly. Moving a handle by hand makes the anchor [`Self::Smooth`].
    Auto,
    /// Handles pointing at the neighbours, a third of the way: the curve turns sharply at the
    /// anchor, and a segment between two vector anchors is straight. Moving a handle by hand
    /// makes the anchor a [`Self::Corner`].
    Vector,
}

impl HandleKind {
    /// Every kind, in the order menus list them.
    pub const ALL: [Self; 5] = [
        Self::Corner,
        Self::Smooth,
        Self::Symmetric,
        Self::Auto,
        Self::Vector,
    ];

    /// Whether the neighbours set the handles rather than the person.
    #[must_use]
    pub const fn is_automatic(self) -> bool {
        matches!(self, Self::Auto | Self::Vector)
    }

    /// The kind an anchor takes once a handle of it is moved by hand: an automatic kind gives
    /// way to the kind it looks like, the others stay.
    #[must_use]
    pub const fn freed(self) -> Self {
        match self {
            Self::Auto => Self::Smooth,
            Self::Vector => Self::Corner,
            kind => kind,
        }
    }
}

/// A junction: anchors of a path's subpaths that are one point, where a branch grows from a
/// curve. Its members lie at one position, each with its own handles; an edit of the point
/// moves them all, and [`Path::settle`] keeps them together.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Junction(pub NonZeroU32);

/// A point of a subpath, with its handles relative to it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchor {
    /// Where the anchor lies.
    pub position: Point,
    /// The handle toward the previous anchor, relative to `position`; `None` for no handle.
    pub handle_in: Option<Vector>,
    /// The handle toward the next anchor, relative to `position`.
    pub handle_out: Option<Vector>,
    /// How the handles relate when one is edited.
    pub kind: HandleKind,
    /// The NURBS weight (1 for every other spline).
    pub weight: f64,
    /// The junction the anchor is a member of, if any.
    pub junction: Option<Junction>,
    /// Whether Edit mode hides it: it draws as ever, but is neither shown nor picked there
    /// ([`crate::hide_points`]). A junction's members share their lead's.
    pub hidden: bool,
}

impl Anchor {
    /// An anchor at `position` with no handles.
    pub const fn corner(position: Point) -> Self {
        Self {
            position,
            handle_in: None,
            handle_out: None,
            kind: HandleKind::Corner,
            weight: 1.0,
            junction: None,
            hidden: false,
        }
    }

    /// The anchor placed by `by`: its point, and its handles by the linear part.
    #[must_use]
    pub fn transformed(self, by: Affine) -> Self {
        Self {
            position: by.apply(self.position),
            handle_in: self.handle_in.map(|handle| by.apply_vector(handle)),
            handle_out: self.handle_out.map(|handle| by.apply_vector(handle)),
            ..self
        }
    }

    /// An anchor at `position` with symmetric handles: `handle_out`, and its opposite in.
    pub fn symmetric(position: Point, handle_out: Vector) -> Self {
        Self {
            position,
            handle_in: Some(-handle_out),
            handle_out: Some(handle_out),
            kind: HandleKind::Symmetric,
            weight: 1.0,
            junction: None,
            hidden: false,
        }
    }
}

/// The kind of curve a subpath draws through its anchors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Spline {
    /// Cubic Béziers between anchors, shaped by their handles.
    #[default]
    Bezier,
    /// Straight lines between anchors; handles are ignored.
    Poly,
    /// A NURBS curve with the anchors as control points.
    Nurbs {
        /// Its order: degree + 1, from 2 to 6.
        order: u8,
        /// Its knots' layout.
        knots: NurbsKnots,
    },
}

impl Spline {
    /// A cubic NURBS through its ends: what a new NURBS path, or a subpath made NURBS, is.
    pub const NURBS: Self = Self::Nurbs {
        order: 4,
        knots: NurbsKnots {
            endpoint: true,
            bezier: false,
        },
    };

    /// Its kind, without a NURBS's order and knots.
    #[must_use]
    pub const fn kind(self) -> SplineKind {
        match self {
            Self::Bezier => SplineKind::Bezier,
            Self::Poly => SplineKind::Poly,
            Self::Nurbs { .. } => SplineKind::Nurbs,
        }
    }
}

/// The kinds of [`Spline`]: what a subpath can be made ([`crate::set_spline`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SplineKind {
    /// Cubic Béziers.
    #[default]
    Bezier,
    /// Straight lines.
    Poly,
    /// A NURBS curve.
    Nurbs,
}

impl SplineKind {
    /// Every kind, in the order menus list them.
    pub const ALL: [Self; 3] = [Self::Bezier, Self::Poly, Self::Nurbs];
}

/// A connected run of anchors.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Subpath {
    /// The anchors in order.
    pub anchors: Vec<Anchor>,
    /// Whether the last anchor joins the first.
    pub closed: bool,
    /// The curve through them.
    pub spline: Spline,
}

/// A path: one or several subpaths, filled together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path {
    /// The subpaths.
    pub subpaths: Vec<Subpath>,
}

/// The handle length that makes four cubic quarters approximate a circle best: 4/3·tan(π/8).
pub(crate) const KAPPA: f64 = 0.552_284_749_830_793_4;

impl Subpath {
    /// How many pairs of anchors follow each other: one from each anchor to the next, and from
    /// the last to the first when it is closed; none under two anchors.
    pub(crate) fn pair_count(&self) -> usize {
        match self.anchors.len() {
            0 | 1 => 0,
            count if self.closed => count,
            count => count - 1,
        }
    }

    /// The segment from anchor `from` to the next one (the first after the last of a closed
    /// subpath): the curve a Bézier subpath draws there, a line for a polyline, and a side of
    /// the control polygon for a NURBS curve. `None` past the last pair.
    pub(crate) fn pair(&self, from: usize) -> Option<Segment> {
        if from >= self.pair_count() {
            return None;
        }
        let count = self.anchors.len();
        let (a, b) = (
            self.anchors.get(from)?,
            self.anchors.get((from + 1) % count)?,
        );
        let handles = if self.spline == Spline::Bezier {
            (a.handle_out, b.handle_in)
        } else {
            (None, None)
        };
        Some(match handles {
            (None, None) => Segment::line(a.position, b.position),
            (out_handle, in_handle) => Segment::cubic(
                a.position,
                a.position + out_handle.unwrap_or(Vector::ZERO),
                b.position + in_handle.unwrap_or(Vector::ZERO),
                b.position,
            ),
        })
    }

    /// The segments this subpath draws, appended to `out`.
    pub fn segments_into(&self, out: &mut Vec<Segment>) {
        let anchors = &self.anchors;
        match self.spline {
            Spline::Bezier | Spline::Poly => {
                out.extend((0..self.pair_count()).filter_map(|from| self.pair(from)));
            }
            Spline::Nurbs { order, knots } => {
                let points: Vec<Point> = anchors.iter().map(|a| a.position).collect();
                let weights: Vec<f64> = anchors.iter().map(|a| a.weight).collect();
                nurbs::segments(
                    &points,
                    &weights,
                    usize::from(order),
                    knots,
                    self.closed,
                    out,
                );
            }
        }
    }
}

impl Path {
    /// The segments of every subpath, as contours: what measures, hit tests and the renderer
    /// read.
    pub fn contours(&self) -> Contours {
        let mut contours = Contours::default();
        self.contours_into(&mut contours);
        contours
    }

    /// [`Self::contours`] into `contours`, reusing its storage.
    pub fn contours_into(&self, contours: &mut Contours) {
        contours.clear();
        for subpath in &self.subpaths {
            let mut segments = Vec::new();
            subpath.segments_into(&mut segments);
            if !segments.is_empty() {
                contours.push(Contour::new(segments, subpath.closed));
            }
        }
    }

    /// The path placed by `by`: each anchor's point, and its handles by the linear part.
    /// Under a transform that keeps angles ([`Affine::is_conformal`]) every anchor keeps its
    /// kind. Under another (a non-uniform scale, a skew), automatic handles no longer follow
    /// their rule, which the neighbours' distances set: auto anchors become smooth, so that the
    /// path keeps its shape when an edit next settles it. Opposite handles stay opposite under
    /// any linear map, and vector handles, a third of the way to the neighbours, follow any
    /// affine transform: symmetric and vector anchors keep their kind.
    #[must_use]
    pub fn transformed(&self, by: Affine) -> Self {
        let conformal = by.is_conformal();
        let subpaths = self
            .subpaths
            .iter()
            .map(|subpath| Subpath {
                anchors: subpath
                    .anchors
                    .iter()
                    .map(|anchor| {
                        let mut placed = anchor.transformed(by);
                        if !conformal && placed.kind == HandleKind::Auto {
                            placed.kind = HandleKind::Smooth;
                        }
                        placed
                    })
                    .collect(),
                closed: subpath.closed,
                spline: subpath.spline,
            })
            .collect();
        Self { subpaths }
    }

    /// A rectangle: four corners, closed.
    pub fn rectangle(bounds: Rect) -> Self {
        let corners = [
            bounds.min,
            Point::new(bounds.max.x, bounds.min.y),
            bounds.max,
            Point::new(bounds.min.x, bounds.max.y),
        ];
        Self {
            subpaths: vec![Subpath {
                anchors: corners.into_iter().map(Anchor::corner).collect(),
                closed: true,
                spline: Spline::Bezier,
            }],
        }
    }

    /// An ellipse made of four cubic quarters with symmetric handles: editable like Blender's
    /// Bézier circle, within 0.03 % of the true ellipse. [`Self::exact_ellipse`] is exact.
    pub fn ellipse(center: Point, radii: Vector) -> Self {
        let (rx, ry) = (radii.x, radii.y);
        let anchors = vec![
            Anchor::symmetric(center + Vector::new(rx, 0.0), Vector::new(0.0, ry * KAPPA)),
            Anchor::symmetric(center + Vector::new(0.0, ry), Vector::new(-rx * KAPPA, 0.0)),
            Anchor::symmetric(
                center + Vector::new(-rx, 0.0),
                Vector::new(0.0, -ry * KAPPA),
            ),
            Anchor::symmetric(center + Vector::new(0.0, -ry), Vector::new(rx * KAPPA, 0.0)),
        ];
        Self {
            subpaths: vec![Subpath {
                anchors,
                closed: true,
                spline: Spline::Bezier,
            }],
        }
    }

    /// An exact ellipse: a closed quadratic NURBS on the eight points of its bounding box, the
    /// corners weighted √2/2, the classic NURBS circle.
    pub fn exact_ellipse(center: Point, radii: Vector) -> Self {
        let (rx, ry) = (radii.x, radii.y);
        let corner = core::f64::consts::FRAC_1_SQRT_2;
        let points = [
            (rx, 0.0, 1.0),
            (rx, ry, corner),
            (0.0, ry, 1.0),
            (-rx, ry, corner),
            (-rx, 0.0, 1.0),
            (-rx, -ry, corner),
            (0.0, -ry, 1.0),
            (rx, -ry, corner),
        ];
        let anchors = points
            .into_iter()
            .map(|(x, y, weight)| Anchor {
                weight,
                ..Anchor::corner(center + Vector::new(x, y))
            })
            .collect();
        Self {
            subpaths: vec![Subpath {
                anchors,
                closed: true,
                spline: Spline::Nurbs {
                    order: 3,
                    knots: NurbsKnots {
                        endpoint: true,
                        bezier: true,
                    },
                },
            }],
        }
    }

    /// A regular polygon of `sides` (3 or more), its first corner at `rotation` radians.
    pub fn polygon(center: Point, radius: f64, sides: usize, rotation: f64) -> Self {
        let sides = sides.max(3);
        let anchors = (0..sides)
            .map(|i| {
                let angle = rotation + core::f64::consts::TAU * i as f64 / sides as f64;
                Anchor::corner(center + Vector::from_angle(angle) * radius)
            })
            .collect();
        Self {
            subpaths: vec![Subpath {
                anchors,
                closed: true,
                spline: Spline::Poly,
            }],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether two paths' contours lie on each other, sampled along each segment.
    fn same_curves(a: &Contours, b: &Contours) {
        assert_eq!(a.contours().len(), b.contours().len());
        for (a, b) in a.contours().iter().zip(b.contours()) {
            assert_eq!(a.segments().len(), b.segments().len());
            for (a, b) in a.segments().iter().zip(b.segments()) {
                for i in 0..=20 {
                    let t = f64::from(i) / 20.0;
                    let gap = (a.eval(t) - b.eval(t)).length();
                    assert!(gap < 1e-9, "{gap} at {t}");
                }
            }
        }
    }

    #[test]
    fn a_path_placed_keeps_its_shape_and_its_kinds_while_angles_stay() {
        let anchors = [
            HandleKind::Corner,
            HandleKind::Smooth,
            HandleKind::Symmetric,
            HandleKind::Auto,
            HandleKind::Vector,
        ]
        .into_iter()
        .enumerate()
        .map(|(index, kind)| {
            let x = 20.0 * f64::from(u8::try_from(index).unwrap());
            Anchor {
                handle_in: Some(Vector::new(-6.0, 2.0)),
                handle_out: Some(Vector::new(6.0, -2.0)),
                kind,
                ..Anchor::corner(Point::new(x, x * 0.5))
            }
        })
        .collect();
        let bezier = Subpath {
            anchors,
            closed: true,
            spline: Spline::Bezier,
        };
        let nurbs = Subpath {
            spline: Spline::NURBS,
            closed: false,
            ..bezier.clone()
        };
        let path = Path {
            subpaths: vec![bezier, nurbs],
        };
        let kinds = |path: &Path| -> Vec<HandleKind> {
            path.subpaths[0]
                .anchors
                .iter()
                .map(|anchor| anchor.kind)
                .collect()
        };
        let turned = Affine::translate(Vector::new(4.0, 1.0))
            * Affine::rotate(0.4)
            * Affine::scale(-1.5, 1.5);
        let placed = path.transformed(turned);
        same_curves(&placed.contours(), &path.contours().transformed(turned));
        assert_eq!(kinds(&placed), kinds(&path));
        // Stretched: handles set by the neighbours are freed; opposite ones stay opposite.
        let stretched = Affine::scale(3.0, 1.0);
        let placed = path.transformed(stretched);
        same_curves(&placed.contours(), &path.contours().transformed(stretched));
        assert_eq!(
            kinds(&placed),
            [
                HandleKind::Corner,
                HandleKind::Smooth,
                HandleKind::Symmetric,
                HandleKind::Smooth,
                HandleKind::Vector,
            ]
        );
    }

    #[test]
    fn an_exact_ellipse_is_exact_and_an_editable_one_close() {
        let center = Point::new(10.0, -4.0);
        let radii = Vector::new(30.0, 20.0);
        let on_ellipse = |p: Point| {
            let d = p - center;
            (d.x / radii.x).powi(2) + (d.y / radii.y).powi(2)
        };
        let exact = Path::exact_ellipse(center, radii).contours();
        assert_eq!(exact.contours()[0].segments().len(), 4);
        for segment in exact.contours()[0].segments() {
            for i in 0..=50 {
                let value = on_ellipse(segment.eval(f64::from(i) / 50.0));
                assert!((value - 1.0).abs() < 1e-14, "{value}");
            }
        }
        let editable = Path::ellipse(center, radii).contours();
        for segment in editable.contours()[0].segments() {
            for i in 0..=50 {
                let value = on_ellipse(segment.eval(f64::from(i) / 50.0));
                assert!((value - 1.0).abs() < 1e-3, "{value}");
            }
        }
    }

    #[test]
    fn bezier_subpaths_use_their_handles_and_poly_ones_ignore_them() {
        let anchors = vec![
            Anchor::symmetric(Point::new(0.0, 0.0), Vector::new(10.0, 0.0)),
            Anchor::corner(Point::new(20.0, 0.0)),
        ];
        let bezier = Subpath {
            anchors: anchors.clone(),
            closed: false,
            spline: Spline::Bezier,
        };
        let mut out = Vec::new();
        bezier.segments_into(&mut out);
        assert!(matches!(out[0], Segment::Cubic(_)));
        let poly = Subpath {
            anchors,
            closed: true,
            spline: Spline::Poly,
        };
        out.clear();
        poly.segments_into(&mut out);
        assert_eq!(out.len(), 2);
        assert!(out.iter().all(|s| matches!(s, Segment::Line(_))));
    }
}

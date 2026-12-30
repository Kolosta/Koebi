//! A Transform geometry node: geometry moved by its own values, then by a transform it takes.
//! Its values scale, then turn, both about its pivot, then move ([`koebi_geom::Transform::about`]):
//! its fields say what it does. Its transform, the identity unless a link brings one (a Transform
//! value's, an object's), applies after them. Muted, it gives its geometry.

use super::*;
use koebi_geom::Transform;

kind!(TransformGeometry);
/// The geometry.
pub const GEOMETRY: In<TransformGeometry, Geometry> = In::new(0);
/// How far it moves, once turned and scaled.
pub const TRANSLATION: In<TransformGeometry, Vector> = In::new(1);
/// How far it turns about the pivot.
pub const ROTATION: In<TransformGeometry, f64> = In::new(2);
/// How much it scales along the axes about the pivot.
pub const SCALE: In<TransformGeometry, Vector> = In::new(3);
/// The point it turns and scales about, in the geometry's space: its object's origin at 0, 0.
pub const PIVOT: In<TransformGeometry, Vector> = In::new(4);
/// A transform applied after its own values: the identity unless a link brings one.
pub const TRANSFORM: In<TransformGeometry, Affine> = In::new(5);
/// The moved geometry.
pub const RESULT: Out<TransformGeometry, Geometry> = Out::new(0);
/// Its definition.
pub const KIND: &NodeKind = &NodeKind {
    id: "koebi.geometry.transform",
    name: "Transform geometry",
    family: Family::Geometry,
    inputs: &[
        GEOMETRY.decl("Geometry"),
        TRANSLATION
            .decl("Translation")
            .quantity(Quantity::Length)
            .initial(Initial::Vector(0.0, 0.0)),
        ROTATION
            .decl("Rotation")
            .quantity(Quantity::Angle)
            .initial(Initial::Float(0.0)),
        SCALE.decl("Scale").initial(Initial::Vector(1.0, 1.0)),
        PIVOT
            .decl("Pivot")
            .quantity(Quantity::Length)
            .initial(Initial::Vector(0.0, 0.0)),
        TRANSFORM.decl("Transform").initial(Initial::Identity),
    ],
    outputs: &[RESULT.decl("Geometry")],
};

/// What it moves geometry by: `transform` after its own values, `own` about `pivot`.
#[must_use]
pub fn affine(own: Transform, pivot: Vector, transform: Affine) -> Affine {
    transform * own.about(pivot)
}

/// The values of its own that move geometry by `affine` alone about `pivot`, but for rounding,
/// written as `like` is ([`Transform::written_as`]). `None` when none can: a skew, or a number
/// that is not finite.
#[must_use]
pub fn own_values(affine: Affine, pivot: Vector, like: Transform) -> Option<Transform> {
    let mut own = affine.decompose().transform.written_as(like);
    // What is left once turned and scaled about the pivot, which only the translation moves.
    own.location = affine.apply(pivot.to_point()).to_vector() - pivot;
    let made = own.about(pivot);
    // Each axis's image against its own length: a skew counts whatever the other axis or the
    // move measure.
    let is_held = |axis: usize| {
        let of =
            |affine: Affine| Vector::new(affine.coefficients[axis], affine.coefficients[axis + 1]);
        let wanted = of(affine);
        (of(made) - wanted).length() <= 1e-12 * wanted.length()
    };
    (made.is_finite() && is_held(0) && is_held(2)).then_some(own)
}

#[cfg(test)]
mod tests {
    use super::*;
    use koebi_geom::Point;

    #[test]
    fn its_transform_applies_after_its_own_values() {
        let own = Transform {
            location: Vector::new(10.0, 0.0),
            rotation: core::f64::consts::FRAC_PI_2,
            scale: Vector::new(2.0, 2.0),
        };
        let pivot = Vector::new(1.0, 1.0);
        let transform = Affine::scale(1.0, 3.0);
        let moved = affine(own, pivot, transform) * Point::new(2.0, 1.0);
        // Scaled about the pivot to (3, 1), turned about it to (1, 3), moved to (11, 3), then
        // stretched along y.
        assert!(
            (moved.x - 11.0).abs() < 1e-12 && (moved.y - 9.0).abs() < 1e-12,
            "{moved:?}"
        );
        // Its own values at rest: its transform alone.
        let alone = affine(Transform::IDENTITY, pivot, transform);
        assert_eq!(alone, transform);
    }

    #[test]
    fn its_own_values_hold_any_affine_without_a_skew_about_any_pivot() {
        let pivot = Vector::new(3.0, -7.0);
        for (rotation, scale) in [
            (0.4, (2.0, 0.5)),
            (4.0, (-1.5, 1.0)),
            (-0.7, (2.0, 0.0)),
            (-0.7, (0.0, 2.0)),
            (0.6, (1e-4, 2e-4)),
            (0.0, (1.0, -1.0)),
        ] {
            let own = Transform {
                location: Vector::new(5.0, 1.0),
                rotation,
                scale: Vector::new(scale.0, scale.1),
            };
            let found = own_values(own.about(pivot), pivot, own).expect("no skew");
            let near = |a: f64, b: f64| (a - b).abs() < 1e-12;
            assert!(
                near(found.location.x, 5.0) && near(found.location.y, 1.0),
                "{found:?}"
            );
            assert!(near(found.rotation, rotation), "{found:?}");
            assert!(
                near(found.scale.x, scale.0) && near(found.scale.y, scale.1),
                "{found:?}"
            );
        }
        let like = Transform::IDENTITY;
        let skewed = Affine::scale(2.0, 1.0) * Affine::rotate(0.5);
        assert_eq!(own_values(skewed, pivot, like), None);
        // A small skew far from the origin, or beside a long axis, is one too.
        let far =
            Affine::translate(Vector::new(1e9, 0.0)) * Affine::new([1.0, 0.0, 1e-6, 1.0, 0.0, 0.0]);
        assert_eq!(own_values(far, pivot, like), None);
        let long = Affine::new([1e9, 0.0, 1e-6, 1.0, 0.0, 0.0]);
        assert_eq!(own_values(long, pivot, like), None);
        assert_eq!(own_values(Affine::scale(f64::NAN, 1.0), pivot, like), None);
    }
}

//! The fields of a transform input ([`super`]): its location and scale in two fields each, its
//! rotation in one, in the rows of its panel. Editing one part keeps the others, and the skew
//! a location, rotation and scale cannot hold ([`Decomposed::to_affine`]). A transform is one
//! node's (a modifier's): no paint holds one, which a Fill or Stroke editor would edit across
//! the selection.

use core::cell::Cell;

use koebi_doc::{Quantity, Value};
use koebi_geom::{Affine, Decomposed};
use koebi_i18n::{n_, tr};
use koebi_ui::{PropertyGroup, Ui};

use super::Shown;
use super::scalar::number_part;
use crate::editors::lengths::Lengths;
use crate::editors::placement::Editing;

/// The rows of a transform's parts, to translate, each with how its numbers read.
pub(crate) const PARTS: [(&str, Quantity); 3] = [
    (n_!("Location"), Quantity::Length),
    (n_!("Rotation"), Quantity::Angle),
    (n_!("Scale"), Quantity::Scalar),
];

/// The parts a transform field showed or wrote last, with the field's place in its layout: what
/// the next frame reads the transform as ([`read`]).
pub(super) type Kept = Option<(usize, Decomposed)>;

/// The fields of a transform input holding `affine`, in `rows`: its location and scale in two
/// fields each, its rotation in one, read as the field at `slot` of its layout last showed or
/// wrote them (`kept`). Editing one part keeps the others, and the skew a location, rotation and
/// scale cannot hold.
pub(super) fn fields(
    ui: &mut Ui<'_>,
    (rows, lengths): (&mut PropertyGroup<'_>, Lengths),
    editing: &mut Editing<'_>,
    shown: Shown<'_>,
    (affine, (slot, kept)): (Affine, (usize, &mut Kept)),
) {
    let parts = read(
        affine,
        kept.filter(|(at, _)| *at == slot).map(|(_, parts)| parts),
    );
    // The parts written this frame, if a field changed one.
    let written = Cell::new(None);
    // The transform once `change` changed its parts, written down.
    let made = |change: &dyn Fn(&mut Decomposed)| {
        let mut changed = parts;
        change(&mut changed);
        if changed != parts {
            written.set(Some(changed));
        }
        Some(Value::Transform(changed.to_affine()))
    };
    let whole = parts.transform;
    for (part, (label, quantity)) in PARTS.into_iter().enumerate() {
        let key = shown.key.with(part as u64);
        let measured = |rect| (rect, quantity, lengths);
        if quantity == Quantity::Angle {
            let at = rows.row(ui, tr(label));
            let shown = Shown { key, ..shown };
            let value = |value, _: &Value| made(&|d: &mut Decomposed| d.transform.rotation = value);
            number_part(ui, measured(at), editing, shown, (whole.rotation, value));
            continue;
        }
        let vector = if part == 0 {
            whole.location
        } else {
            whole.scale
        };
        let rects = rows.vector(ui, tr(label), ["X", "Y"]);
        for (axis, rect) in rects.into_iter().enumerate() {
            let component = if axis == 0 { vector.x } else { vector.y };
            let shown = Shown {
                key: key.with(axis as u64),
                ..shown
            };
            let value = |value: f64, _: &Value| {
                made(&|d: &mut Decomposed| {
                    let target = if part == 0 {
                        &mut d.transform.location
                    } else {
                        &mut d.transform.scale
                    };
                    if axis == 0 {
                        target.x = value;
                    } else {
                        target.y = value;
                    }
                })
            };
            number_part(ui, measured(rect), editing, shown, (component, value));
        }
    }
    *kept = Some((slot, written.get().unwrap_or(parts)));
}

/// The parts `affine` reads as: those `kept`, while they still make it; else its own, written
/// as those were ([`Transform::written_as`](koebi_geom::Transform::written_as)).
/// [`Affine::decompose`] gives a positive x scale and a turn within half a turn of none, where
/// the parts a field wrote may be mirrored, turned further, or flat along both axes, which has no
/// turn of its own.
fn read(affine: Affine, kept: Option<Decomposed>) -> Decomposed {
    let found = affine.decompose();
    match kept {
        Some(kept) if is_near(kept.to_affine(), affine) => kept,
        Some(kept) => Decomposed {
            transform: found.transform.written_as(kept.transform),
            skew: found.skew,
        },
        None => found,
    }
}

/// Whether `a` and `b` are the same transform but for rounding.
fn is_near(a: Affine, b: Affine) -> bool {
    let size = (b.coefficients.iter()).fold(1.0_f64, |size, value| size.max(value.abs()));
    (a.coefficients.iter().zip(b.coefficients)).all(|(x, y)| (x - y).abs() <= 1e-9 * size)
}

#[cfg(test)]
mod tests {
    use koebi_geom::{Transform, Vector};

    use super::*;

    fn parts(rotation: f64, scale: (f64, f64)) -> Decomposed {
        Decomposed {
            transform: Transform {
                location: Vector::new(3.0, 4.0),
                rotation,
                scale: Vector::new(scale.0, scale.1),
            },
            skew: 0.0,
        }
    }

    #[test]
    fn parts_kept_read_as_written_while_they_make_the_transform() {
        // Mirrored, turned past half a turn, flat along both axes: none reads back from the
        // matrix alone.
        for kept in [
            parts(0.5, (-1.0, 2.0)),
            parts(4.0, (1.5, 1.0)),
            parts(0.7, (0.0, 0.0)),
        ] {
            assert_eq!(read(kept.to_affine(), Some(kept)), kept);
        }
    }

    #[test]
    fn a_transform_changed_elsewhere_reads_as_the_parts_kept_are_written() {
        let kept = parts(0.5, (-1.0, 2.0));
        // Moved by another editor: its own parts, mirrored as the kept ones.
        let moved = parts(0.6, (-1.0, 2.0)).to_affine();
        let found = read(moved, Some(kept));
        assert!(found.transform.scale.x < 0.0);
        assert!((found.transform.rotation - 0.6).abs() < 1e-9);
        assert!(is_near(found.to_affine(), moved));
        // Nothing kept: as decomposed.
        assert_eq!(read(moved, None), moved.decompose());
    }
}

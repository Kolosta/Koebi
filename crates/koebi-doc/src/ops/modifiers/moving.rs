//! What moves geometry, read from and written to the inputs of the nodes that do: Transform
//! geometry, by its own values about its pivot then by its transform ([`transform_geometry`]),
//! and Translate, Rotate and Scale geometry, each one way.
//!
//! Applying an object's transform writes to them in two ways:
//!
//! - **[`take`]:** a Transform geometry moves what it moved further, all of it said by its own
//!   values when they can hold it, so that its fields say it; else its transform, which applies
//!   after them, takes the rest, and they keep what they said.
//! - **[`follow`]:** the space a node works in moves, and it moves on in it what it moved: its
//!   pivot stays at the same point of the drawing.

use koebi_geom::{Affine, Transform, Vector};

use super::{INPUT, RESULT};
use crate::graph::Graph;
use crate::kinds::{rotate_geometry, scale_geometry, transform_geometry, translate_geometry};
use crate::ops::{Document, Edit, LinkId, NodeId, OpError, SocketRef, add, link, set_input};
use crate::value::{SocketValue, Value};

/// What a node moves its geometry by, as its inputs hold it.
#[derive(Clone, Copy, Debug)]
enum Moves {
    /// A Transform geometry's: its own values about its pivot, then its transform.
    Transform {
        own: Transform,
        pivot: Vector,
        transform: Affine,
    },
    /// A Translate geometry's.
    Translate(Vector),
    /// A Rotate geometry's.
    Rotate { angle: f64, pivot: Vector },
    /// A Scale geometry's.
    Scale { scale: Vector, pivot: Vector },
}

impl Moves {
    /// What `node` moves its geometry by, whatever drives its inputs; `None` for a node that
    /// moves none.
    fn of(graph: &Graph, node: NodeId) -> Option<Self> {
        fn held<T: SocketValue>(node: &crate::Node, input: usize, default: T) -> T {
            node.input(input).and_then(T::from_value).unwrap_or(default)
        }
        let node = graph.node(node)?;
        let number = |input: usize| held(node, input, 0.0);
        let vector = |input: usize| held(node, input, Vector::ZERO);
        let factors = |input: usize| held(node, input, Vector::new(1.0, 1.0));
        let id = node.kind().id();
        if id == transform_geometry::KIND.id {
            Some(Self::Transform {
                own: Transform {
                    location: vector(transform_geometry::TRANSLATION.index()),
                    rotation: number(transform_geometry::ROTATION.index()),
                    scale: factors(transform_geometry::SCALE.index()),
                },
                pivot: vector(transform_geometry::PIVOT.index()),
                transform: held(
                    node,
                    transform_geometry::TRANSFORM.index(),
                    Affine::IDENTITY,
                ),
            })
        } else if id == translate_geometry::KIND.id {
            Some(Self::Translate(vector(
                translate_geometry::TRANSLATION.index(),
            )))
        } else if id == rotate_geometry::KIND.id {
            Some(Self::Rotate {
                angle: number(rotate_geometry::ANGLE.index()),
                pivot: vector(rotate_geometry::PIVOT.index()),
            })
        } else if id == scale_geometry::KIND.id {
            Some(Self::Scale {
                scale: factors(scale_geometry::SCALE.index()),
                pivot: vector(scale_geometry::PIVOT.index()),
            })
        } else {
            None
        }
    }
}

/// Whether no link drives what `node` does to the geometry it takes.
fn is_free(graph: &Graph, node: NodeId) -> bool {
    graph.node(node).is_some_and(|found| {
        (0..found.kind().input_count())
            .filter(|&input| input != INPUT)
            .all(|input| graph.links_into(SocketRef::new(node, input)).is_empty())
    })
}

/// The inputs that make a Transform geometry move by `own`, then by `transform`.
fn written(own: Transform, transform: Affine) -> [(usize, Value); 4] {
    use transform_geometry::{ROTATION, SCALE, TRANSFORM, TRANSLATION};
    [
        (TRANSLATION.index(), own.location.into_value()),
        (ROTATION.index(), own.rotation.into_value()),
        (SCALE.index(), own.scale.into_value()),
        (TRANSFORM.index(), transform.into_value()),
    ]
}

/// Makes Transform geometry `node` move by `baked` too, after all it moves by: in its own
/// values about its pivot, its transform at rest, when no link drives any of them and they can
/// hold it, else in its transform. Returns whether it did: not when a link drives the transform
/// that would take it.
///
/// # Errors
///
/// When an edit fails.
pub(in crate::ops) fn take(
    doc: &mut Document,
    node: NodeId,
    baked: Affine,
) -> Result<bool, OpError> {
    let graph = doc.graph();
    let Some(Moves::Transform {
        own,
        pivot,
        transform,
    }) = Moves::of(graph, node)
    else {
        return Ok(false);
    };
    let input = transform_geometry::TRANSFORM.index();
    let whole = baked * transform_geometry::affine(own, pivot, transform);
    let held = (is_free(graph, node))
        .then(|| transform_geometry::own_values(whole, pivot, own))
        .flatten();
    if let Some(own) = held {
        for (input, value) in written(own, Affine::IDENTITY) {
            set_input(doc, node, input, value)?;
        }
        return Ok(true);
    }
    if !graph.links_into(SocketRef::new(node, input)).is_empty() {
        return Ok(false);
    }
    set_input(doc, node, input, (baked * transform).into_value())?;
    Ok(true)
}

/// Puts a Transform geometry of its own on link `id`: what the link carried then moves by
/// `baked`.
///
/// # Errors
///
/// When an edit fails.
pub(in crate::ops) fn insert(doc: &mut Document, id: LinkId, baked: Affine) -> Result<(), OpError> {
    let Some(&crate::Link { from, to, .. }) = doc.graph().link_of(id) else {
        return Err(crate::EditError::NoLink(id).into());
    };
    doc.apply(Edit::Unlink(id))?;
    let moved = add(doc, transform_geometry::KIND)?;
    take(doc, moved, baked)?;
    link(doc, from, SocketRef::new(moved, INPUT), None, None)?;
    link(doc, SocketRef::new(moved, RESULT), to, None, None)?;
    Ok(())
}

/// Whether `a` and `b` turn, scale and skew alike, but for rounding.
fn is_alike(a: Affine, b: Affine) -> bool {
    let (a, b) = (&a.coefficients[..4], &b.coefficients[..4]);
    let size = (a.iter().chain(b)).fold(0.0_f64, |size, x| size.max(x.abs()));
    (a.iter().zip(b)).all(|(x, y)| (x - y).abs() <= 1e-9 * size)
}

/// What a node's inputs become, but those a link drives: they keep what it brings.
struct Followed<'a> {
    graph: &'a Graph,
    node: NodeId,
    inputs: Vec<(usize, Value)>,
}

impl Followed<'_> {
    /// Checks that `inputs`, which have to change, can.
    fn free(&self, inputs: &[usize]) -> Result<(), OpError> {
        let into = |input: usize| self.graph.links_into(SocketRef::new(self.node, input));
        if inputs.iter().any(|&input| !into(input).is_empty()) {
            return Err(OpError::Driven);
        }
        Ok(())
    }

    /// Makes `input` hold `value`.
    fn set(&mut self, input: usize, value: impl SocketValue) -> Result<(), OpError> {
        self.free(&[input])?;
        self.inputs.push((input, value.into_value()));
        Ok(())
    }
}

/// The inputs of `node` that change so that it moves on what it moved once the space it works in
/// moves by `baked`, which `inverse` undoes: its pivot, at the same point of the drawing, and
///
/// - **a Transform geometry's** own values, unless the space only moves, holding what they did,
///   its transform doing what it did after them; what they cannot hold (a turn under a stretch,
///   which skews) goes with it to the transform alone, its own values at rest;
/// - **a Translate's** translation, mapped as vectors are;
/// - **a Rotate's** angle, the other way under a mirror;
/// - **a Scale's** factors, exchanged under a quarter turn.
///
/// `None` for a node that moves no geometry.
///
/// # Errors
///
/// [`OpError::Driven`] when a link drives one that has to change, [`OpError::Inexact`] when a
/// turn or a scale would be none in the space moved: under a stretch, or a turn of unequal
/// factors.
pub(in crate::ops) fn follow(
    graph: &Graph,
    node: NodeId,
    baked: Affine,
    inverse: Affine,
) -> Result<Option<Vec<(usize, Value)>>, OpError> {
    let Some(moves) = Moves::of(graph, node) else {
        return Ok(None);
    };
    let mut to = Followed {
        graph,
        node,
        inputs: Vec::new(),
    };
    let followed = |affine: Affine| baked * affine * inverse;
    let at = |pivot: Vector| baked.apply(pivot.to_point()).to_vector();
    let [a, b, _, d, _, _] = baked.coefficients;
    match moves {
        Moves::Transform {
            own,
            pivot,
            transform,
        } => {
            use transform_geometry::{PIVOT, ROTATION, SCALE, TRANSFORM, TRANSLATION};
            let moved = at(pivot);
            // What rests, or only changes place, stays as it is, whatever rounding would make
            // of it.
            let mut held = Some(own);
            if !is_alike(baked, Affine::IDENTITY) {
                to.free(&[TRANSLATION.index(), ROTATION.index(), SCALE.index()])?;
                if own != Transform::IDENTITY {
                    held = transform_geometry::own_values(followed(own.about(pivot)), moved, own);
                }
            }
            to.free(&[TRANSFORM.index()])?;
            let after = match held {
                Some(_) => transform,
                None => transform_geometry::affine(own, pivot, transform),
            };
            let held = held.unwrap_or(Transform::IDENTITY);
            if held != own {
                to.set(TRANSLATION.index(), held.location)?;
                to.set(ROTATION.index(), held.rotation)?;
                to.set(SCALE.index(), held.scale)?;
            }
            if after != Affine::IDENTITY {
                to.set(TRANSFORM.index(), followed(after))?;
            }
            to.set(PIVOT.index(), moved)?;
        }
        Moves::Translate(translation) => {
            if !is_alike(baked, Affine::IDENTITY) {
                let input = translate_geometry::TRANSLATION.index();
                to.set(input, baked.apply_vector(translation))?;
            }
        }
        Moves::Rotate { angle, pivot } => {
            // Any turn stays as it is under a turn and a scale of both axes alike.
            if !is_alike(baked, Affine::new([a, b, -b, a, 0.0, 0.0])) {
                let input = rotate_geometry::ANGLE.index();
                to.free(&[input])?;
                let wanted = followed(Affine::rotate(angle));
                let angle = [angle, -angle]
                    .into_iter()
                    .find(|&angle| is_alike(Affine::rotate(angle), wanted))
                    .ok_or(OpError::Inexact)?;
                to.set(input, angle)?;
            }
            to.set(rotate_geometry::PIVOT.index(), at(pivot))?;
        }
        Moves::Scale { scale, pivot } => {
            // Any scale stays as it is under one along the axes.
            if !is_alike(baked, Affine::scale(a, d)) {
                let input = scale_geometry::SCALE.index();
                to.free(&[input])?;
                let wanted = followed(Affine::scale(scale.x, scale.y));
                let scale = [scale, Vector::new(scale.y, scale.x)]
                    .into_iter()
                    .find(|scale| is_alike(Affine::scale(scale.x, scale.y), wanted))
                    .ok_or(OpError::Inexact)?;
                to.set(input, scale)?;
            }
            to.set(scale_geometry::PIVOT.index(), at(pivot))?;
        }
    }
    Ok(Some(to.inputs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NodeKind;

    /// What a node of `kind` set by `values` takes once its space moves by `baked`.
    fn followed(
        kind: &'static NodeKind,
        values: &[(usize, Value)],
        baked: Affine,
    ) -> Result<Vec<(usize, Value)>, OpError> {
        let mut doc = Document::new();
        let node = doc.add_node(kind).expect("a node");
        for (input, value) in values {
            set_input(&mut doc, node, *input, value.clone()).expect("set");
        }
        let inverse = baked.inverse().expect("a transform that undoes");
        follow(doc.graph(), node, baked, inverse).map(|inputs| inputs.expect("it moves geometry"))
    }

    #[test]
    fn a_turn_follows_a_mirror_the_other_way() {
        // Applying a transform keeps a mirror in it: none reaches the chains that way.
        let (angle, pivot) = (
            rotate_geometry::ANGLE.index(),
            rotate_geometry::PIVOT.index(),
        );
        let values = [
            (angle, Value::Float(0.3)),
            (pivot, Value::Vector(Vector::new(4.0, 1.0))),
        ];
        let mirror = Affine::scale(-2.0, 2.0);
        assert_eq!(
            followed(rotate_geometry::KIND, &values, mirror),
            Ok(vec![
                (angle, Value::Float(-0.3)),
                (pivot, Value::Vector(Vector::new(-8.0, 2.0))),
            ])
        );
    }

    #[test]
    fn what_is_not_a_number_follows_nothing() {
        let angle = rotate_geometry::ANGLE.index();
        let scale = scale_geometry::SCALE.index();
        let baked = Affine::rotate(0.4) * Affine::scale(2.0, 1.0);
        for (kind, input, value) in [
            (rotate_geometry::KIND, angle, Value::Float(f64::NAN)),
            (
                scale_geometry::KIND,
                scale,
                Value::Vector(Vector::new(f64::NAN, 1.0)),
            ),
        ] {
            assert_eq!(
                followed(kind, &[(input, value)], baked),
                Err(OpError::Inexact)
            );
        }
    }

    #[test]
    fn a_transform_at_rest_stays_at_rest_exactly_but_for_its_pivot() {
        let baked = Affine::rotate(0.7) * Affine::scale(3.0, 0.1);
        let inputs = followed(transform_geometry::KIND, &[], baked).expect("followed");
        let pivot = (
            transform_geometry::PIVOT.index(),
            Value::Vector(Vector::ZERO),
        );
        assert_eq!(inputs, [pivot]);
    }
}

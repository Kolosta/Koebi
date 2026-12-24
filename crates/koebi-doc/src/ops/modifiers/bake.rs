//! What applying a path object's transform does to its modifiers ([`super`]): the space they
//! work in moves, and their inputs follow, so that the object keeps its look.
//!
//! - **A geometry chain reading the object's space** (a Boolean's) takes what is baked at its
//!   source ([`bake_at_source`]): its Transform modifiers are conjugated, its Offsets' distances
//!   scale.
//! - **An instancing chain** keeps its copies where they lie ([`bake_arrays`]): each Array's
//!   layout is conjugated as far as its inputs can say it.

use koebi_geom::{Affine, Vector};

use super::{Chain, INPUT, chain, chain_order, feeding, is_geometry_modifier, is_shared_modifier};
use crate::graph::Graph;
use crate::kinds::{array, offset, path_object, transform_geometry};
use crate::ops::{
    Document, Edit, NodeId, OpError, SocketRef, add, bake_into, is_kind, link, set_input,
};
use crate::value::{ArrayLine, ArrayMode, SocketValue, Value};

/// Whether a modifier of path object `object`'s geometry chain reads the object's world
/// transform: a Boolean reading its operand in the object's space.
pub(in crate::ops) fn reads_world(graph: &Graph, object: NodeId) -> bool {
    let world = SocketRef::new(object, path_object::WORLD.index());
    graph.links_from(world).any(|link| {
        is_geometry_modifier(graph, link.to.node)
            && chain(graph, object, Chain::Geometry).any(|node| node == link.to.node)
    })
}

/// The scale of `affine` when it scales both axes alike, turned or mirrored: what lengths in
/// its space grow by. `None` for a stretch or a skew.
fn uniform_scale(affine: Affine) -> Option<f64> {
    let [a, b, c, d, _, _] = affine.coefficients;
    let size = a.hypot(b);
    let tolerance = 1e-9 * size.max(1.0);
    let is_turned = (a - d).abs() <= tolerance && (b + c).abs() <= tolerance;
    let is_mirrored = (a + d).abs() <= tolerance && (b - c).abs() <= tolerance;
    (is_turned || is_mirrored).then_some(size)
}

/// Moves path object `object`'s geometry by `baked` at its chain's source, for a chain that
/// reads the object's space ([`reads_world`]): that space moves by `baked` too, so what the
/// chain reads in it stays where it is. Each transform modifier is conjugated, so that it moves
/// what it moved as before, and each Offset's distance grows as lengths do. The source takes
/// `baked` when it is the chain's alone and can take it exactly, else a Transform geometry node
/// of its own does, just after it. Returns how many Offsets could not keep their look: under a
/// stretch or a skew, which no distance grows alike, their distance takes the mean scale.
///
/// # Errors
///
/// When a modifier of the chain gives its result to something else too, which would move
/// with it ([`OpError::Shared`]), `baked` cannot be undone ([`OpError::Degenerate`]), a link
/// drives a transform modifier's transform or an Offset's distance ([`OpError::Driven`]), or an
/// edit fails.
pub(in crate::ops) fn bake_at_source(
    doc: &mut Document,
    object: NodeId,
    baked: Affine,
) -> Result<usize, OpError> {
    let order = chain_order(doc, object, Chain::Geometry);
    if order.iter().any(|node| is_shared_modifier(doc, *node)) {
        return Err(OpError::Shared);
    }
    let inverse = baked.inverse().ok_or(OpError::Degenerate)?;
    let scale = uniform_scale(baked);
    let mean = baked.determinant().abs().sqrt();
    let mut unkept = 0;
    let mut changed = Vec::new();
    let graph = doc.graph();
    for node in &order {
        let is_transform = is_kind(graph, *node, transform_geometry::KIND.id);
        let input = if is_transform {
            transform_geometry::TRANSFORM.index()
        } else if is_kind(graph, *node, offset::KIND.id) {
            offset::DISTANCE.index()
        } else {
            continue;
        };
        if !graph.links_into(SocketRef::new(*node, input)).is_empty() {
            return Err(OpError::Driven);
        }
        let current = graph.node(*node).and_then(|node| node.input(input));
        let value = if is_transform {
            let current = current
                .and_then(Affine::from_value)
                .unwrap_or(Affine::IDENTITY);
            Value::Transform(baked * current * inverse)
        } else {
            unkept += usize::from(scale.is_none());
            let current = current.and_then(f64::from_value).unwrap_or(0.0);
            Value::Float(current * scale.unwrap_or(mean))
        };
        changed.push((*node, input, value));
    }
    for (node, input, value) in changed {
        set_input(doc, node, input, value)?;
    }
    let Some(&first) = order.first() else {
        return Ok(unkept);
    };
    let into = SocketRef::new(first, INPUT);
    let Some(&id) = doc.graph().links_into(into).first() else {
        return Ok(unkept);
    };
    let source = doc
        .graph()
        .link_of(id)
        .map(|link| link.from)
        .ok_or(OpError::Customized("the chain has no source"))?;
    if doc.graph().links_from(source).count() == 1 && bake_into(doc, source.node, baked)? {
        return Ok(unkept);
    }
    doc.apply(Edit::Unlink(id))?;
    let moved = add(doc, transform_geometry::KIND)?;
    let transform = transform_geometry::TRANSFORM.index();
    set_input(doc, moved, transform, Value::Transform(baked))?;
    link(
        doc,
        source,
        SocketRef::new(moved, transform_geometry::GEOMETRY.index()),
        None,
        None,
    )?;
    link(
        doc,
        SocketRef::new(moved, transform_geometry::RESULT.index()),
        into,
        None,
        None,
    )?;
    Ok(unkept)
}

/// Whether `a` and `b` are the same transform, within a share of their size.
fn is_near(a: Affine, b: Affine) -> bool {
    let size =
        (a.coefficients.iter().chain(&b.coefficients)).fold(1.0_f64, |most, x| most.max(x.abs()));
    (a.coefficients.iter().zip(b.coefficients)).all(|(x, y)| (x - y).abs() <= 1e-9 * size)
}

/// Whether `a` and `b` give the same transform in either order.
fn commutes(a: Affine, b: Affine) -> bool {
    is_near(a * b, b * a)
}

/// The scale of `affine` when it scales both axes alike, along them: no turn, no mirror.
fn axis_uniform_scale(affine: Affine) -> Option<f64> {
    let [a, b, c, d, _, _] = affine.coefficients;
    let tolerance = 1e-9 * a.abs().max(1.0);
    (a > 0.0 && (a - d).abs() <= tolerance && b.abs() <= tolerance && c.abs() <= tolerance)
        .then_some(a)
}

/// Whether `affine` scales along the axes alone, each by a positive factor: what keeps bounds
/// in proportion.
fn is_axis_scale(affine: Affine) -> bool {
    let [a, b, c, d, _, _] = affine.coefficients;
    let tolerance = 1e-9 * a.abs().max(d.abs()).max(1.0);
    a > 0.0 && d > 0.0 && b.abs() <= tolerance && c.abs() <= tolerance
}

/// The input of Array `node` that its layout moves by, the value it takes once `baked` moves
/// what the Array copies, and whether the copies then lie where they lay:
///
/// - **Transform:** its step, conjugated: always.
/// - **Line:** its offset or its end, as `baked` maps vectors; its shares of the size stay.
///   Each copy turns and scales about its own origin as before when `baked` keeps those turns
///   and scales (a turn under a turn, a scale of both axes alike, no move), and the shares of
///   the size hold when `baked` scales along the axes.
/// - **Circle:** its radius, by the scale: when `baked` scales both axes alike, with no turn
///   (the circle starts on the x axis) and, for copies turned with it, no move (it turns about
///   the object's origin). Else the mean scale.
///
/// `None` for a node that is no Array, or lays out nothing but its original.
fn array_follows(
    doc: &Document,
    node: NodeId,
    baked: Affine,
    inverse: Affine,
) -> Option<(Option<(usize, Value)>, bool)> {
    let current = doc.graph().node(node)?;
    let read = |input: usize| current.input(input);
    let float = |input: usize| read(input).and_then(f64::from_value).unwrap_or(0.0);
    let vector = |input: usize| {
        read(input)
            .and_then(Vector::from_value)
            .unwrap_or(Vector::ZERO)
    };
    let mode = read(array::MODE.index())
        .and_then(ArrayMode::from_value)
        .unwrap_or_default();
    let count = read(array::COUNT.index())
        .and_then(i64::from_value)
        .unwrap_or(1);
    if count <= 1 && mode != ArrayMode::Circle {
        return None;
    }
    Some(match mode {
        ArrayMode::Transform => {
            let step = read(array::STEP.index())
                .and_then(Affine::from_value)
                .unwrap_or(Affine::IDENTITY);
            let input = array::STEP.index();
            (
                Some((input, Value::Transform(baked * step * inverse))),
                true,
            )
        }
        ArrayMode::Line => {
            let growth = read(array::GROWTH.index())
                .and_then(Vector::from_value)
                .unwrap_or(Vector::new(1.0, 1.0));
            let is_in_place = commutes(baked, Affine::rotate(float(array::SPIN.index())))
                && commutes(baked, Affine::scale(growth.x, growth.y));
            let line = read(array::LINE.index())
                .and_then(ArrayLine::from_value)
                .unwrap_or_default();
            let moved = |input: usize| {
                let value = Value::Vector(baked.apply_vector(vector(input)));
                Some((input, value))
            };
            match line {
                ArrayLine::Relative => (None, is_in_place && is_axis_scale(baked)),
                ArrayLine::Offset => (moved(array::OFFSET.index()), is_in_place),
                ArrayLine::Endpoint => (moved(array::END.index()), is_in_place),
            }
        }
        ArrayMode::Circle => {
            let scale = axis_uniform_scale(baked);
            let is_aligned = read(array::ALIGN.index())
                .and_then(bool::from_value)
                .unwrap_or(true);
            let [.., x, y] = baked.coefficients;
            let is_still = x.abs().max(y.abs()) <= 1e-9;
            let factor = scale.unwrap_or_else(|| baked.determinant().abs().sqrt());
            let radius = Value::Float(float(array::RADIUS.index()) * factor);
            let is_kept = scale.is_some() && (!is_aligned || is_still);
            (Some((array::RADIUS.index(), radius)), is_kept)
        }
    })
}

/// Keeps the copies of path object `object`'s Arrays where they lie when what it draws moves
/// by `baked` in its own space, its transform losing as much: each Array's layout is
/// conjugated by `baked`, as far as its inputs can say it ([`array_follows`]). Returns how many
/// Arrays could not keep their copies where they lay: their layout follows as closely as it
/// can.
///
/// # Errors
///
/// When an Array gives its copies to something else too, which would change with it, or the
/// chain copies another node's layer than the object's drawing, which does not move with it
/// ([`OpError::Shared`]); when `baked` cannot be undone ([`OpError::Degenerate`]), a link drives
/// an Array's layout, which its stored values would not tell ([`OpError::Driven`]), or an edit
/// fails.
pub(in crate::ops) fn bake_arrays(
    doc: &mut Document,
    object: NodeId,
    baked: Affine,
) -> Result<usize, OpError> {
    let order = chain_order(doc, object, Chain::Instancing);
    if order.is_empty() || baked == Affine::IDENTITY {
        return Ok(0);
    }
    let graph = doc.graph();
    let copied = order
        .first()
        .and_then(|first| feeding(graph, SocketRef::new(*first, INPUT)));
    if order.iter().any(|node| is_shared_modifier(doc, *node))
        || copied.is_some_and(|copied| Some(copied) != Chain::Instancing.start(object))
    {
        return Err(OpError::Shared);
    }
    // Its layout as stored is its layout: no link drives it.
    let is_driven = |node: NodeId| {
        (1..array::KIND.inputs.len())
            .any(|input| !graph.links_into(SocketRef::new(node, input)).is_empty())
    };
    if order.iter().any(|&node| is_driven(node)) {
        return Err(OpError::Driven);
    }
    let inverse = baked.inverse().ok_or(OpError::Degenerate)?;
    let mut unkept = 0;
    let mut changed = Vec::new();
    for &node in &order {
        let Some((input, is_kept)) = array_follows(doc, node, baked, inverse) else {
            continue;
        };
        if let Some((input, value)) = input {
            changed.push((node, input, value));
        }
        unkept += usize::from(!is_kept);
    }
    for (node, input, value) in changed {
        set_input(doc, node, input, value)?;
    }
    Ok(unkept)
}

//! What the Node Graph shows of a socket's value ([`Previewer::inspect`], ADR 0037): a picture
//! of what it draws, or the value itself.
//!
//! - **Pictures:** a layer draws itself; a geometry its outline, filled with the color the caller
//!   gives; a paint its vignette ([`Previewer::vignette`]); a coverage what it covers, an outline
//!   filled with the caller's color, a layer's opacity the layer itself.
//! - **Scopes:** inside node groups, the socket is read in the scope of the uses the editor
//!   entered, outermost first (ADR 0036). A use nothing evaluated yet is evaluated then.
//! - **What it gives, not what it would:** a muted paint gives what passes through it, or
//!   nothing, where its vignette shows what it would paint unmuted.
//! - **Kept** while the socket gives the same value: asking again gives the same program,
//!   revision included, and allocates nothing. The evaluator of the graph a node lies in keeps
//!   its pictures: the document's, or a use's scope, whose pictures go with it. When that
//!   evaluator forgets what no output holds, it forgets the pictures of nodes gone and those
//!   its cache no longer gives the value of: outputs computed again, or to compute again.

use std::sync::Arc;

use koebi_core::LinearRgba;
use koebi_geom::{Contours, FillRule};

use super::{Context, CoverageValue, Draw, Evaluator, LayerValue, Out, Previewer, Program, kept};
use crate::graph::{Graph, NodeId, SocketRef};
use crate::value::Value;

/// A socket of a node, as [`Previewer::inspect`] reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Inspected {
    /// Input `index`: what its link gives, the link's conversion included, or its own value.
    /// A multi-input gives nothing: it takes several values. An input's own geometry is made
    /// again each time it is read, and compared with the last one's: inputs that link only
    /// (a Preview's) have none.
    Input(usize),
    /// Output `index`.
    Output(usize),
}

/// What a socket gives, as the Node Graph shows it ([`Previewer::inspect`]).
#[derive(Clone, Debug, PartialEq)]
pub enum Inspection {
    /// A picture: a program of its own ([`Program::page`] is the node), over a transparent page
    /// that its bounds fill.
    Picture(Arc<Program>),
    /// A picture of nothing: a layer, a geometry, a paint or a coverage that draws nothing.
    Empty,
    /// A value that is no picture: a boolean, a whole number, a number, a vector, a color, a
    /// transform, a text or a choice.
    Value(Value),
    /// Nothing: an unlinked input with no value of its own, an invalid link, an output that
    /// gives nothing (a muted node's without an input of its type, an object's inside a
    /// group), a socket that does not exist, or a scope that cannot be reached.
    Nothing,
}

/// The last picture of a socket in a scope, and what it was made from.
#[derive(Clone, Debug)]
pub(super) struct Pictured {
    /// What the socket gave.
    out: Out,
    /// The color its outline was filled with, for a geometry or an outline
    /// ([`is_filled`]).
    color: LinearRgba,
    /// What it drew.
    program: Option<Arc<Program>>,
}

/// Whether the picture of `out` fills an outline with the caller's color: a geometry's, or an
/// outline a coverage covers. Other pictures do not depend on it.
fn is_filled(out: &Out) -> bool {
    match out {
        Out::Geometry(_) => true,
        Out::Coverage(coverage) => matches!(**coverage, CoverageValue::Outline { .. }),
        Out::None | Out::Value(_) | Out::Paint(_) | Out::Layer(_) | Out::Object(_) => false,
    }
}

/// What names a picture in the evaluator of the graph its node lies in: the node and its
/// socket.
pub(super) type PictureKey = (NodeId, Inspected);

impl Previewer<'_> {
    /// What `socket` of `node` gives, in the scope of `uses`: the uses of node groups an editor
    /// entered, outermost first, each in the graph of the one before; empty for the document's
    /// graph. A geometry, and an outline a coverage covers, are filled with `color`.
    ///
    /// Asking again when the socket gives the same value gives the same program, revision
    /// included, and allocates nothing: the canvas draws it again only when it changed.
    pub fn inspect(
        &mut self,
        uses: &[NodeId],
        node: NodeId,
        socket: Inspected,
        color: LinearRgba,
    ) -> Inspection {
        let Self { evaluator, context } = self;
        scoped(evaluator, context, uses, |evaluator, context| {
            evaluator.inspection(context, (node, socket), color)
        })
        .unwrap_or(Inspection::Nothing)
    }
}

/// What `read` gives in the scope of `uses`, from `context`'s graph inward
/// ([`Previewer::inspect`]): `None` when a use is not one to evaluate.
fn scoped(
    evaluator: &mut Evaluator,
    context: &Context<'_>,
    uses: &[NodeId],
    read: impl FnOnce(&mut Evaluator, &Context<'_>) -> Inspection,
) -> Option<Inspection> {
    match uses.split_first() {
        None => Some(read(evaluator, context)),
        Some((&user, inner)) => evaluator
            .in_scope(context, user, |evaluator, context| {
                scoped(evaluator, context, inner, read)
            })
            .flatten(),
    }
}

impl Evaluator {
    /// What socket `key` of `context`'s graph gives ([`Previewer::inspect`]).
    fn inspection(
        &mut self,
        context: &Context<'_>,
        (node, socket): PictureKey,
        color: LinearRgba,
    ) -> Inspection {
        let Some(kind) = context.graph().node(node).map(crate::Node::kind) else {
            return Inspection::Nothing;
        };
        let out = match socket {
            Inspected::Input(index) if kind.input(index).is_some_and(|(_, multi)| !multi) => {
                self.input(context, node, index)
            }
            Inspected::Output(index) if index < kind.output_count() => {
                self.pull(context, node, index).0
            }
            Inspected::Input(_) | Inspected::Output(_) => Out::None,
        };
        match out {
            Out::None | Out::Value(Value::None | Value::Geometry(_)) => Inspection::Nothing,
            Out::Value(value) => Inspection::Value(value),
            Out::Object(referred) => Inspection::Value(Value::Object(Some(referred.object))),
            out => self.picture((node, socket), out, color),
        }
    }

    /// Forgets the pictures of nodes no longer in `graph`, the graph this evaluator evaluates,
    /// and those whose value its cache no longer gives: an output computed again since, or to
    /// compute again; for an input, every source linked into it. An unlinked input's own value
    /// stays while its node does.
    pub(super) fn forget_pictures(&mut self, graph: &Graph) {
        let Self {
            pictures,
            cache,
            dirty,
            ..
        } = self;
        pictures.retain(|&(node, socket), pictured| {
            let gives = |key| {
                !dirty.contains(&key)
                    && cache
                        .get(&key)
                        .is_some_and(|entry| entry.out.is_same(&pictured.out))
            };
            graph.node(node).is_some()
                && match socket {
                    Inspected::Output(index) => gives((node, index)),
                    Inspected::Input(index) => {
                        let links = graph.links_into(SocketRef::new(node, index));
                        links.is_empty()
                            || (links.iter())
                                .filter_map(|&id| graph.link_of(id))
                                .any(|link| gives((link.from.node, link.from.index)))
                    }
                }
        });
    }

    /// The picture of `out`, what the socket `key` names gives: its last one when it gives the
    /// same, and when it draws the same, the last program, revision included.
    fn picture(&mut self, key: PictureKey, out: Out, color: LinearRgba) -> Inspection {
        if let Some(last) = self.pictures.get(&key)
            && last.out.is_same(&out)
            && (last.color == color || !is_filled(&out))
        {
            return last
                .program
                .clone()
                .map_or(Inspection::Empty, Inspection::Picture);
        }
        let page = key.0;
        let program = match &out {
            Out::Layer(layer) => self.fitted(page, layer),
            Out::Geometry(outline) => self.filled(page, outline, FillRule::NonZero, color),
            Out::Paint(paint) => self.swatched(page, paint),
            Out::Coverage(coverage) => match &**coverage {
                CoverageValue::Outline { outline, rule } => {
                    self.filled(page, outline, *rule, color)
                }
                CoverageValue::Layer(layer) => self.fitted(page, layer),
            },
            Out::None | Out::Value(_) | Out::Object(_) => None,
        };
        let program = kept(self.pictures.get(&key).map(|last| &last.program), program);
        let shown = program
            .clone()
            .map_or(Inspection::Empty, Inspection::Picture);
        self.pictures.insert(
            key,
            Pictured {
                out,
                color,
                program,
            },
        );
        shown
    }

    /// The program of `outline` filled with `color` by `rule` ([`Evaluator::fitted`]).
    fn filled(
        &mut self,
        page: NodeId,
        outline: &Arc<Contours>,
        rule: FillRule,
        color: LinearRgba,
    ) -> Option<Arc<Program>> {
        let layer = Arc::new(LayerValue::Draw(Draw {
            object: None,
            outline: Arc::clone(outline),
            line: None,
            rule,
            color,
            opacity: 1.0,
        }));
        self.fitted(page, &layer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Document;
    use crate::Edit;
    use crate::eval::Scope;
    use crate::graph::{GroupSocket, Interface, KindRef, SocketRef};
    use crate::kinds::{path_object, preview, rectangle};
    use crate::ops::{self, Shape};
    use crate::value::{Quantity, SocketType};
    use koebi_geom::Vector;

    const GRAY: LinearRgba = LinearRgba::new(0.5, 0.5, 0.5, 1.0);

    #[test]
    fn pictures_are_forgotten_with_their_node_or_once_no_cache_holds_their_value() {
        let (mut doc, page) = ops::new_document().unwrap();
        let shape = Shape::Rectangle(Vector::new(4.0, 2.0));
        let (first, second) = (
            ops::add_shape(&mut doc, page.stack, shape.clone()).unwrap(),
            ops::add_shape(&mut doc, page.stack, shape).unwrap(),
        );
        // A group drawing what enters it, used once: a picture inside its scope.
        let socket = |name: &str| GroupSocket {
            name: name.into(),
            ty: SocketType::Layer,
            quantity: Quantity::Scalar,
        };
        let interface = Interface {
            inputs: vec![socket("Layer")],
            outputs: Vec::new(),
        };
        let group = doc.add_group("Shown", interface).unwrap();
        let graph = &doc.graph().group(group).unwrap().graph;
        let input = (graph.nodes())
            .find(|node| matches!(node.kind(), KindRef::GroupInput(_)))
            .map(crate::Node::id)
            .unwrap();
        let shown = doc
            .add_node_in(&[group], KindRef::Static(preview::KIND))
            .unwrap();
        doc.link_in(&[group], SocketRef::new(input, 0), SocketRef::new(shown, 0))
            .unwrap();
        let user = doc.use_group(group).unwrap();
        let layer = path_object::LAYER.index();
        doc.link(SocketRef::new(second, layer), SocketRef::new(user, 0))
            .unwrap();
        let mut evaluator = Evaluator::new();
        let asked = |evaluator: &mut Evaluator, doc: &Document| {
            let mut previewer = evaluator.previewer(doc);
            let output = Inspected::Output(layer);
            previewer.inspect(&[], first, output, GRAY);
            previewer.inspect(&[], second, output, GRAY);
            previewer.inspect(&[user], shown, Inspected::Input(0), GRAY);
        };
        asked(&mut evaluator, &doc);
        assert_eq!(evaluator.pictures.len(), 2);
        // Evaluated again with nothing changed: all kept.
        evaluator.programs(&doc);
        assert_eq!(evaluator.pictures.len(), 2);
        // The first object gone: its picture with it.
        ops::delete(&mut doc, first).unwrap();
        evaluator.programs(&doc);
        let kept: Vec<NodeId> = evaluator.pictures.keys().map(|key| key.0).collect();
        assert_eq!(kept, [second]);
        // Read in the use's scope, kept by its evaluator: gone with it.
        let scope = |evaluator: &Evaluator| evaluator.scopes.get(&user).map(Scope::picture_count);
        assert_eq!(scope(&evaluator), Some(1));
        doc.apply(Edit::RemoveNode(user)).unwrap();
        evaluator.programs(&doc);
        assert_eq!(scope(&evaluator), None);
        let kept: Vec<NodeId> = evaluator.pictures.keys().map(|key| key.0).collect();
        assert_eq!(kept, [second]);
    }

    #[test]
    fn pictures_are_forgotten_once_the_cache_gives_their_value_no_more() {
        let (mut doc, page) = ops::new_document().unwrap();
        let shape = Shape::Rectangle(Vector::new(4.0, 2.0));
        let object = ops::add_shape(&mut doc, page.stack, shape).unwrap();
        let into = SocketRef::new(object, path_object::GEOMETRY.index());
        let link = doc.graph().links_into(into)[0];
        let geometry = doc.graph().link_of(link).unwrap().from.node;
        assert_eq!(
            doc.graph().node(geometry).unwrap().kind().id(),
            rectangle::KIND.id
        );
        // A Preview reading the object's layer, itself pictured; a rectangle nothing reads.
        let shown = doc.add_node(preview::KIND).unwrap();
        let layer = path_object::LAYER.index();
        doc.link(SocketRef::new(object, layer), SocketRef::new(shown, 0))
            .unwrap();
        let loose = doc.add_node(rectangle::KIND).unwrap();
        let mut evaluator = Evaluator::new();
        let ask = |evaluator: &mut Evaluator, doc: &Document| {
            let mut previewer = evaluator.previewer(doc);
            previewer.inspect(&[], geometry, Inspected::Output(0), GRAY);
            previewer.inspect(&[], object, Inspected::Output(layer), GRAY);
            previewer.inspect(&[], shown, Inspected::Input(0), GRAY);
            previewer.inspect(&[], loose, Inspected::Output(0), GRAY);
        };
        ask(&mut evaluator, &doc);
        evaluator.programs(&doc);
        assert_eq!(evaluator.pictures.len(), 4);
        let size = |doc: &mut Document, node, width| {
            let value = Value::Vector(Vector::new(width, 2.0));
            let index = rectangle::SIZE.index();
            doc.apply(Edit::SetInput { node, index, value }).unwrap();
        };
        // Made larger, the rectangle the page draws gives new geometry, and the object a new
        // layer: the pictures of both go, the Preview's with them.
        size(&mut doc, geometry, 8.0);
        evaluator.programs(&doc);
        let kept: Vec<NodeId> = evaluator.pictures.keys().map(|key| key.0).collect();
        assert_eq!(kept, [loose]);
        // The one nothing reads is to compute again: its picture goes too.
        size(&mut doc, loose, 8.0);
        evaluator.programs(&doc);
        assert_eq!(evaluator.pictures.len(), 0);
        ask(&mut evaluator, &doc);
        assert_eq!(evaluator.pictures.len(), 4);
    }
}

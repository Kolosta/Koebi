//! Why a paint covers no region of its own ([`uncovered`]), which Paint to Geometry then does not
//! give (ADR 0043): what the Node Graph says of the link.

use super::{Graph, LinkId, LinkStatus, SocketRef};
use crate::kinds::{
    instanced_fill, paint_to_geometry, pattern_fill, stroke, switch::paint as switch,
};
use crate::transforms;
use crate::value::{SocketValue, StrokeUnits, Value};

/// Why a paint covers no region that the document decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Uncovered {
    /// A stroke measured in the view's pixels: it covers another region at each zoom.
    ViewStroke,
    /// A pattern or an instanced fill: it draws objects over a region.
    Picture,
}

/// Why the paint `link` of `graph` gives a Paint to Geometry covers no region. `None` when it
/// covers one, when `link` is another link or an invalid one, and for a paint that enters the
/// node group `graph` is of, or comes out of a use of one: which paint it is, its nodes do not
/// say.
///
/// Allocates nothing.
#[must_use]
pub fn uncovered(graph: &Graph, link: LinkId) -> Option<Uncovered> {
    let ends = graph.link_of(link)?;
    let is_paint = ends.to.index == paint_to_geometry::PAINT.index()
        && transforms::is_kind(graph, ends.to.node, paint_to_geometry::KIND.id);
    if !is_paint || !matches!(graph.status(link), Some(LinkStatus::Valid(_))) {
        return None;
    }
    let mut from = ends.from;
    // Through what passes a paint on as it is, to the paint: valid links close no cycle.
    loop {
        let node = graph.node(from.node)?;
        let id = node.kind().id();
        let read = |input: usize| transforms::input_value(graph, SocketRef::new(from.node, input));
        let passed = if node.is_muted() {
            node.kind().muted_input(from.index)?
        } else if id == switch::KIND.id {
            match read(switch::SWITCH.index()) {
                Some(Value::Bool(true)) => switch::TRUE.index(),
                _ => switch::FALSE.index(),
            }
        } else if id == stroke::KIND.id {
            let units = read(stroke::UNITS.index())
                .as_ref()
                .and_then(StrokeUnits::from_value);
            return (units == Some(StrokeUnits::Viewport)).then_some(Uncovered::ViewStroke);
        } else {
            let draws = id == pattern_fill::KIND.id || id == instanced_fill::KIND.id;
            return draws.then_some(Uncovered::Picture);
        };
        from = transforms::valid_source(graph, SocketRef::new(from.node, passed))?.0;
    }
}

//! Node graphs.

use super::*;
use crate::semantic;
use koebi_design::define::*;

koebi_design::tokens! {
    group NODE_GRAPH: Component, start = LIST_ROW::END;

    /// Node graph: background color.
    NODE_GRAPH_BACKGROUND_COLOR_DEFAULT = "node-graph.background.color.default": Color ->
        semantic::BACKGROUND_SURFACE_CANVAS;
    /// Node graph: grid line color, the color of the grid's dots.
    NODE_GRAPH_GRID_LINE_COLOR_DEFAULT = "node-graph.grid-line.color.default": Color ->
        semantic::BORDER_COLOR_TREE_LINE_DEFAULT;
    /// Node graph: smallest space between the dots of the grid on screen.
    NODE_GRAPH_GRID_SPACING = "node-graph.grid.spacing": Dimension -> VIEWPORT_GRID_SPACING;
    /// Node graph: diameter of the grid's dots.
    NODE_GRAPH_GRID_DOT_SIZE = "node-graph.grid.dot-size": Dimension -> VIEWPORT_GRID_DOT_SIZE;
    /// Node graph: how many steps of the grid's finer level one step of its coarse level holds.
    NODE_GRAPH_GRID_SUBDIVISIONS = "node-graph.grid.subdivisions": Number = 5.0, range(2.0, 10.0);
    /// Node graph: space between the columns of nodes laid out automatically.
    NODE_GRAPH_LAYOUT_GAP_HORIZONTAL = "node-graph.layout.gap.horizontal": Dimension =
        px(48.0), range(0.0, 400.0);
    /// Node graph: space between the nodes of a column laid out automatically.
    NODE_GRAPH_LAYOUT_GAP_VERTICAL = "node-graph.layout.gap.vertical": Dimension =
        px(20.0), range(0.0, 400.0);
    /// Node graph: zoom factor of one wheel notch or key press.
    NODE_GRAPH_ZOOM_STEP = "node-graph.zoom-step": Number -> VIEWPORT_ZOOM_STEP;
    /// Node graph: how far one wheel notch pans the canvas, in logical pixels.
    NODE_GRAPH_PAN_STEP = "node-graph.pan-step": Number -> VIEWPORT_PAN_STEP;
    /// Node graph: how long framing the nodes takes.
    NODE_GRAPH_FRAME_DURATION = "node-graph.frame.duration": Duration -> VIEWPORT_FRAME_DURATION;
    /// Node graph: how framing the nodes eases.
    NODE_GRAPH_FRAME_EASING = "node-graph.frame.easing": CubicBezier -> VIEWPORT_FRAME_EASING;
    /// Node graph: the inside of a selection box, as a viewport's.
    NODE_GRAPH_BOX_FILL = "node-graph.box.fill": Color -> VIEWPORT_BOX_FILL;
    /// Node graph: the edge of a selection box, as a viewport's.
    NODE_GRAPH_BOX_BORDER = "node-graph.box.border": Color -> VIEWPORT_BOX_BORDER;
    /// Node graph: the line cutting links, drawn as the pointer goes.
    NODE_GRAPH_CUT_COLOR = "node-graph.cut.color": Color -> NODE_GRAPH_BOX_BORDER;
    /// Node graph: the width of the line cutting links, on screen.
    NODE_GRAPH_CUT_WIDTH = "node-graph.cut.width": Dimension = px(1.0), range(0.5, 8.0);
    /// Node graph: how long each dash of the line cutting links, and each gap, looks on screen,
    /// a dash's round ends included; one hardly longer than the line is wide draws it whole.
    NODE_GRAPH_CUT_DASH = "node-graph.cut.dash": Dimension = px(3.0), range(0.0, 32.0);
}

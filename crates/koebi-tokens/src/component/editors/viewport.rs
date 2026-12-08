//! Viewports: the canvas, its guides and the cursor.

use super::*;
use crate::semantic;
use koebi_design::define::*;

koebi_design::tokens! {
    group VIEWPORT: Component, start = TOOL_PALETTE::END;

    /// Viewport: canvas background.
    VIEWPORT_CANVAS_BACKGROUND = "viewport.canvas.background": Color ->
        semantic::BACKGROUND_SURFACE_CANVAS;
    /// Viewport: guide color.
    VIEWPORT_GUIDE_COLOR = "viewport.guide.color": Color -> semantic::BORDER_COLOR_BLUE_DEFAULT;
    /// Viewport: page border color.
    VIEWPORT_PAGE_BORDER = "viewport.page.border": Color = hex("#00000070");
    /// Viewport: page name background, hovered.
    VIEWPORT_PAGE_NAME_BACKGROUND_HOVER = "viewport.page-name.background.hover": Color =
        hex("#FFFFFF2B");
    /// Viewport: border of the active page, where new objects go.
    VIEWPORT_PAGE_BORDER_ACTIVE = "viewport.page.border-active": Color = hex("#FFAA40");
    /// Viewport: page name color.
    VIEWPORT_PAGE_NAME_COLOR = "viewport.page-name.color": Color ->
        semantic::TEXT_COLOR_SECONDARY_DEFAULT;
    /// Viewport: the active page's name color.
    VIEWPORT_PAGE_NAME_COLOR_ACTIVE = "viewport.page-name.color-active": Color ->
        semantic::TEXT_COLOR_PRIMARY_DEFAULT;
    /// Viewport: height of a page's name, above its top left corner.
    VIEWPORT_PAGE_NAME_HEIGHT = "viewport.page-name.height": Dimension = px(18.0),
        range(12.0, 40.0);
    /// Viewport: room between a page's name and the page.
    VIEWPORT_PAGE_NAME_GAP = "viewport.page-name.gap": Dimension = px(4.0), range(0.0, 16.0);
    /// Viewport: room on each side of a page's name, inside its hover background.
    VIEWPORT_PAGE_NAME_PADDING = "viewport.page-name.padding": Dimension = px(4.0),
        range(0.0, 16.0);
    /// Viewport: corner radius of a page name's hover background.
    VIEWPORT_PAGE_NAME_RADIUS = "viewport.page-name.radius": Dimension = px(3.0),
        range(0.0, 9.0);
    /// Viewport: origin outline color.
    VIEWPORT_ORIGIN_OUTLINE = "viewport.origin.outline": Color = hex("#000000B0");
    /// Viewport: cursor ring color.
    VIEWPORT_CURSOR_RING = "viewport.cursor.ring": Color -> semantic::STATIC_TEXT_COLOR_WHITE;
    /// Viewport: cursor ring accent color.
    VIEWPORT_CURSOR_RING_ACCENT = "viewport.cursor.ring-accent": Color = hex("#D73220");
    /// Viewport: cursor tick color.
    VIEWPORT_CURSOR_TICK = "viewport.cursor.tick": Color -> semantic::STATIC_TEXT_COLOR_BLACK;
    /// Viewport: cursor axis x color.
    VIEWPORT_CURSOR_AXIS_X = "viewport.cursor.axis-x": Color = hex("#F03823");
    /// Viewport: cursor axis y color.
    VIEWPORT_CURSOR_AXIS_Y = "viewport.cursor.axis-y": Color = hex("#12B867");
    /// Viewport: radius of the 2D cursor's ring.
    VIEWPORT_CURSOR_RADIUS = "viewport.cursor.radius": Dimension = px(10.0), range(4.0, 40.0);
    /// Viewport: width of the 2D cursor's ring and ticks.
    VIEWPORT_CURSOR_WIDTH = "viewport.cursor.width": Dimension = px(2.0), range(1.0, 6.0);
    /// Viewport: thumbnail background.
    VIEWPORT_THUMBNAIL_BACKGROUND = "viewport.thumbnail.background": Color ->
        semantic::STATIC_TEXT_COLOR_WHITE;
    /// Viewport: thumbnail border color.
    VIEWPORT_THUMBNAIL_BORDER = "viewport.thumbnail.border": Color = hex("#00000070");
    /// Viewport: crosshair color.
    VIEWPORT_CROSSHAIR = "viewport.crosshair": Color -> semantic::STATIC_TEXT_COLOR_WHITE;
    /// Viewport: color of the canvas grid's dots.
    VIEWPORT_GRID_COLOR = "viewport.grid.color": Color ->
        semantic::BORDER_COLOR_TREE_LINE_DEFAULT;
    /// Viewport: smallest space between the dots of the grid on screen; the finer level fades
    /// in below it.
    VIEWPORT_GRID_SPACING = "viewport.grid.spacing": Dimension = px(24.0), range(4.0, 200.0);
    /// Viewport: diameter of the grid's dots.
    VIEWPORT_GRID_DOT_SIZE = "viewport.grid.dot-size": Dimension = px(2.0), range(1.0, 8.0);
    /// Viewport: how many steps of the grid's finer level one step of its coarse level holds:
    /// 10 keeps the dots on powers of ten, among the rulers' ticks.
    VIEWPORT_GRID_SUBDIVISIONS = "viewport.grid.subdivisions": Number = 10.0, range(2.0, 10.0);
    /// Viewport: thickness of a ruler.
    VIEWPORT_RULER_SIZE = "viewport.ruler.size": Dimension = px(20.0), range(8.0, 64.0);
    /// Viewport: background of the rulers.
    VIEWPORT_RULER_BACKGROUND = "viewport.ruler.background": Color ->
        semantic::BACKGROUND_RAISED_DEFAULT;
    /// Viewport: ticks of the rulers.
    VIEWPORT_RULER_TICK = "viewport.ruler.tick": Color -> semantic::BORDER_COLOR_DEFAULT;
    /// Viewport: numbers of the rulers.
    VIEWPORT_RULER_LABEL = "viewport.ruler.label": Color -> semantic::TEXT_COLOR_SECONDARY_DEFAULT;
    /// Viewport: the marks of the pointer's position on the rulers.
    VIEWPORT_RULER_CURSOR = "viewport.ruler.cursor": Color -> semantic::BACKGROUND_ACCENT_DEFAULT;
    /// Viewport: length of the rulers' minor ticks, a share of a ruler's thickness.
    VIEWPORT_RULER_MINOR = "viewport.ruler.minor": Number = 0.3, range(0.0, 1.0);
    /// Viewport: the shade over what lies outside the preview zone while it is edited.
    VIEWPORT_ZONE_SHADE = "viewport.zone.shade": Color = hex("#00000066");
    /// Viewport: the edge and the handles of the preview zone while it is edited.
    VIEWPORT_ZONE_EDGE = "viewport.zone.edge": Color -> semantic::BACKGROUND_ACCENT_DEFAULT;
    /// Viewport: the side of the preview zone's handles.
    VIEWPORT_ZONE_HANDLE = "viewport.zone.handle": Dimension = px(8.0), range(4.0, 24.0);
    /// Viewport: contour of the active object, in every viewport.
    VIEWPORT_SELECTION_ACTIVE = "viewport.selection.active": Color = hex("#FFAA40");
    /// Viewport: contour of the other selected objects.
    VIEWPORT_SELECTION_SELECTED = "viewport.selection.selected": Color = hex("#F15800");
    /// Viewport: width of the active object's contour.
    VIEWPORT_SELECTION_ACTIVE_WIDTH = "viewport.selection.active-width": Dimension = px(2.0),
        range(0.5, 8.0);
    /// Viewport: width of the other selected objects' contours.
    VIEWPORT_SELECTION_WIDTH = "viewport.selection.width": Dimension = px(1.5), range(0.5, 8.0);
    /// Viewport: the length of a dash, and of a gap, of the selection's dashed marks: the lines
    /// to parents, the bounds of groups and instances.
    VIEWPORT_SELECTION_DASH = "viewport.selection.dash": Dimension = px(4.0), range(1.0, 16.0);
    /// Viewport: the diameter of a selected object's origin dot.
    VIEWPORT_SELECTION_ORIGIN = "viewport.selection.origin": Dimension = px(6.0), range(2.0, 16.0);
    /// Viewport: how near a click selects an object's edge, in logical pixels.
    VIEWPORT_SELECTION_REACH = "viewport.selection.reach": Dimension = px(4.0), range(0.0, 8.0);
    /// Viewport: inside of the box a drag of the Select tool draws.
    VIEWPORT_BOX_FILL = "viewport.box.fill": Color = hex("#FFFFFF14");
    /// Viewport: edge of that box.
    VIEWPORT_BOX_BORDER = "viewport.box.border": Color = hex("#FFFFFFB0");
    /// Viewport: how near a target a snapping transform lands on it, in logical pixels.
    VIEWPORT_SNAP_REACH = "viewport.snap.reach": Dimension = px(12.0), range(2.0, 48.0);
    /// Viewport: the pen's rubber band, from the last point placed to the pointer, in the
    /// viewport drawing alone.
    VIEWPORT_PEN_BAND = "viewport.pen.band": Color -> semantic::BORDER_COLOR_BLUE_DEFAULT;
    /// Viewport: width of the pen's rubber band.
    VIEWPORT_PEN_BAND_WIDTH = "viewport.pen.band-width": Dimension = px(1.5), range(0.5, 6.0);
    /// Viewport: how near the first point a click of the pen closes the curve, in logical
    /// pixels.
    VIEWPORT_PEN_CLOSE_REACH = "viewport.pen.close-reach": Dimension = px(9.0),
        range(2.0, 32.0);
    /// Viewport: the side of the points the pen placed, and of its handles' ends: Edit mode's.
    VIEWPORT_PEN_POINT = "viewport.pen.point": Dimension -> EDIT_HANDLE_POINT;
    /// Viewport: how near a curve of the drawing the pen aims at it while Shift is held, to
    /// trace along it, in logical pixels.
    VIEWPORT_PEN_FOLLOW_REACH = "viewport.pen.follow-reach": Dimension = px(24.0),
        range(4.0, 64.0);
    /// Viewport: the part of a curve the pen traces, and the diamond on the point it aims at.
    VIEWPORT_PEN_TRACE = "viewport.pen.trace": Color -> semantic::BORDER_COLOR_MAGENTA_DEFAULT;
    /// Viewport: width of the part of a curve the pen traces.
    VIEWPORT_PEN_TRACE_WIDTH = "viewport.pen.trace-width": Dimension = px(3.0), range(1.0, 8.0);
    /// Viewport: the side of the diamond on the point of a curve the pen aims at.
    VIEWPORT_PEN_DIAMOND = "viewport.pen.diamond": Dimension = px(13.0), range(6.0, 32.0);
    /// Viewport: how far a curve drawn by hand may stray from the pointer's path, in logical
    /// pixels: farther, fewer and smoother cubics.
    VIEWPORT_FREEHAND_TOLERANCE = "viewport.freehand.tolerance": Dimension = px(2.0),
        range(0.25, 16.0);
    /// Viewport: space between the groups of the header's controls.
    VIEWPORT_HEADER_GAP = "viewport.header.gap": Dimension = px(12.0), range(0.0, 48.0);
    /// Viewport: width of the stroke chip's ring in the header.
    VIEWPORT_CHIP_RING = "viewport.chip.ring": Dimension = px(4.0), range(2.0, 8.0);
    /// Viewport: the diagonal across a fill or stroke chip that paints nothing.
    VIEWPORT_CHIP_NONE = "viewport.chip.none": Color -> semantic::BORDER_COLOR_RED_DEFAULT;
    /// Viewport: zoom factor of one wheel notch or zoom step.
    VIEWPORT_ZOOM_STEP = "viewport.zoom-step": Number = 1.15, range(1.01, 4.0);
    /// Viewport: how far one wheel notch pans the canvas, in logical pixels.
    VIEWPORT_PAN_STEP = "viewport.pan-step": Number = 48.0, range(4.0, 400.0);
    /// Viewport: how long framing the document or resetting the view takes.
    VIEWPORT_FRAME_DURATION = "viewport.frame.duration": Duration ->
        semantic::ANIMATION_DURATION_PAGE;
    /// Viewport: how framing the document or resetting the view eases.
    VIEWPORT_FRAME_EASING = "viewport.frame.easing": CubicBezier -> semantic::ANIMATION_EASING_MOVE;
}

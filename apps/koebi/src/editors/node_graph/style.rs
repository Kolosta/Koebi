//! The Node Graph's colors and metrics, from the `component.node-graph.*`, `node-box.*`,
//! `node-port.*` and `node-cable.*` tokens.

use std::time::Duration;

use koebi_core::{Color, LinearRgba};
use koebi_design::DesignSystem;
use koebi_design::value::CubicBezier;
use koebi_doc::{Family, Node, SocketType};
use koebi_render::DotGrid;
use koebi_tokens::component as c;

/// How the Node Graph looks.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Style {
    /// Behind the nodes.
    pub(super) canvas: Color,
    /// The grid of dots.
    pub(super) dots: DotGrid,
    /// A node's header, tinted by its family: each family's color, in the order of
    /// [`family_index`].
    headers: [Color; 13],
    /// A header without a family: a node group's, a kind this version does not know.
    pub(super) header: Color,
    pub(super) body: Color,
    pub(super) border: Color,
    pub(super) border_width: f32,
    /// A selected node's border, and the active node's.
    pub(super) border_selected: Color,
    pub(super) border_active: Color,
    pub(super) border_width_selected: f32,
    pub(super) text: Color,
    /// A muted node's header, in place of its family's tint.
    pub(super) header_muted: Color,
    /// A muted node's title and labels.
    pub(super) text_muted: Color,
    pub(super) radius: f32,
    /// Inside a node, on each side, and above its first row and below its last.
    pub(super) padding: f32,
    pub(super) padding_vertical: f32,
    pub(super) header_height: f32,
    pub(super) row_height: f32,
    /// Between a node's rows.
    pub(super) row_gap: f32,
    pub(super) min_width: f32,
    /// Between a label and the field right of it.
    pub(super) label_gap: f32,
    /// The narrowest a field right of its label is.
    pub(super) field_min_width: f32,
    /// The narrowest an object field's dropdown is, its buttons after it.
    pub(super) object_min_width: f32,
    /// What a node shows of a socket (ADR 0037).
    pub(super) preview: Preview,
    /// Each socket type's color, in the order of [`type_index`].
    sockets: [Color; 14],
    pub(super) socket_size: f32,
    pub(super) socket_border: Color,
    pub(super) socket_border_width: f32,
    /// Between the links' ends on a socket that takes several.
    pub(super) multi_gap: f32,
    pub(super) link: Color,
    pub(super) link_invalid: Color,
    /// What a muted node passes through, drawn across it from its input to its output.
    pub(super) link_muted: Color,
    pub(super) link_width: f32,
    /// Between the columns and between the nodes of a column, laid out automatically.
    pub(super) gaps: [f32; 2],
    pub(super) zoom_step: f64,
    pub(super) pan_step: f64,
    pub(super) frame_duration: Duration,
    pub(super) frame_easing: CubicBezier,
    /// A selection box's inside and edge.
    pub(super) box_fill: Color,
    pub(super) box_border: Color,
    /// The line cutting links: its color, its width and its dashes' length on screen.
    pub(super) cut: Color,
    pub(super) cut_width: f32,
    pub(super) cut_dash: f32,
}

/// How a node shows what a socket gives (ADR 0037): a picture in a square, over a checkerboard
/// where it is transparent, or a value on the sunken background.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Preview {
    /// The square's side.
    pub(super) size: f32,
    pub(super) radius: f32,
    /// Between the sides of a value and its text.
    pub(super) padding: f32,
    /// Behind a value, and behind a picture its socket gives nothing of.
    pub(super) background: Color,
    /// The checkerboard's light squares and dark ones.
    pub(super) checker: [Color; 2],
    pub(super) checker_size: f32,
    /// What a geometry and an outline a mask covers are filled with.
    pub(super) fill: LinearRgba,
}

impl Preview {
    fn resolve(design: &DesignSystem) -> Self {
        Self {
            size: design.get(c::NODE_BOX_PREVIEW_SIZE).max(1.0),
            radius: design
                .get(c::NODE_BOX_PREVIEW_CORNER_RADIUS_DEFAULT)
                .max(0.0),
            padding: design
                .get(c::NODE_BOX_PREVIEW_PADDING_HORIZONTAL_DEFAULT)
                .max(0.0),
            background: design.get(c::NODE_BOX_PREVIEW_BACKGROUND_COLOR_DEFAULT),
            checker: [
                design.get(c::NODE_BOX_PREVIEW_CHECKER_COLOR_LIGHT),
                design.get(c::NODE_BOX_PREVIEW_CHECKER_COLOR_DARK),
            ],
            checker_size: design
                .get(c::NODE_BOX_PREVIEW_CHECKER_SIZE_DEFAULT)
                .max(1.0),
            fill: Color::to_linear(design.get(c::NODE_BOX_PREVIEW_FILL_COLOR_DEFAULT)),
        }
    }
}

impl Style {
    pub(super) fn resolve(design: &DesignSystem) -> Self {
        let header = design.get(c::NODE_BOX_HEADER_BACKGROUND_COLOR_DEFAULT);
        let tint = design.get(c::NODE_BOX_HEADER_TINT).clamp(0.0, 1.0);
        let families = [
            c::NODE_BOX_FAMILY_COLOR_DOCUMENT,
            c::NODE_BOX_FAMILY_COLOR_PAGE,
            c::NODE_BOX_FAMILY_COLOR_OBJECT,
            c::NODE_BOX_FAMILY_COLOR_GEOMETRY,
            c::NODE_BOX_FAMILY_COLOR_INSTANCING,
            c::NODE_BOX_FAMILY_COLOR_PAINT,
            c::NODE_BOX_FAMILY_COLOR_COMPOSITION,
            c::NODE_BOX_FAMILY_COLOR_VALUE,
            c::NODE_BOX_FAMILY_COLOR_MATH,
            c::NODE_BOX_FAMILY_COLOR_CONVERSION,
            c::NODE_BOX_FAMILY_COLOR_LOGIC,
            c::NODE_BOX_FAMILY_COLOR_INSPECTION,
            c::NODE_BOX_FAMILY_COLOR_GROUP,
        ];
        let sockets = [
            c::NODE_PORT_TYPE_COLOR_BOOL,
            c::NODE_PORT_TYPE_COLOR_INT,
            c::NODE_PORT_TYPE_COLOR_FLOAT,
            c::NODE_PORT_TYPE_COLOR_VECTOR,
            c::NODE_PORT_TYPE_COLOR_COLOR,
            c::NODE_PORT_TYPE_COLOR_TRANSFORM,
            c::NODE_PORT_TYPE_COLOR_GEOMETRY,
            c::NODE_PORT_TYPE_COLOR_PAINT,
            c::NODE_PORT_TYPE_COLOR_LAYER,
            c::NODE_PORT_TYPE_COLOR_COVERAGE,
            c::NODE_PORT_TYPE_COLOR_TEXT,
            c::NODE_PORT_TYPE_COLOR_ENUM,
            c::NODE_PORT_TYPE_COLOR_ANY,
            c::NODE_PORT_TYPE_COLOR_OBJECT,
        ];
        Self {
            canvas: design.get(c::NODE_GRAPH_BACKGROUND_COLOR_DEFAULT),
            dots: DotGrid {
                step: 1.0,
                // A whole number from 2 to 10, as the token's range says.
                #[allow(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "a small whole number"
                )]
                subdivisions: design
                    .get(c::NODE_GRAPH_GRID_SUBDIVISIONS)
                    .round()
                    .clamp(2.0, 10.0) as u32,
                min_distance: design.get(c::NODE_GRAPH_GRID_SPACING).max(1.0),
                size: design.get(c::NODE_GRAPH_GRID_DOT_SIZE).max(1.0),
                color: design.get(c::NODE_GRAPH_GRID_LINE_COLOR_DEFAULT),
            },
            // Each family's color through the header, as much as the tint says.
            headers: families.map(|family| header.mix_oklab(design.get(family), tint)),
            header,
            body: design.get(c::NODE_BOX_BODY_BACKGROUND_COLOR_DEFAULT),
            border: design.get(c::NODE_BOX_BORDER_COLOR_DEFAULT),
            border_width: design.get(c::NODE_BOX_BORDER_WIDTH_DEFAULT).max(0.0),
            border_selected: design.get(c::NODE_BOX_BORDER_COLOR_SELECTED),
            border_active: design.get(c::NODE_BOX_BORDER_COLOR_ACTIVE),
            border_width_selected: design.get(c::NODE_BOX_BORDER_WIDTH_SELECTED).max(0.0),
            text: design.get(c::NODE_BOX_TEXT_COLOR_DEFAULT),
            header_muted: design.get(c::NODE_BOX_HEADER_BACKGROUND_COLOR_MUTED),
            text_muted: design.get(c::NODE_BOX_TEXT_COLOR_MUTED),
            radius: design.get(c::NODE_BOX_CORNER_RADIUS_DEFAULT).max(0.0),
            padding: design.get(c::NODE_BOX_PADDING_HORIZONTAL_DEFAULT).max(0.0),
            padding_vertical: design.get(c::NODE_BOX_PADDING_VERTICAL_DEFAULT).max(0.0),
            header_height: design.get(c::NODE_BOX_HEADER_SIZE_HEIGHT).max(1.0),
            row_height: design.get(c::NODE_BOX_ROW_SIZE_HEIGHT).max(1.0),
            row_gap: design.get(c::NODE_BOX_ROW_GAP).max(0.0),
            min_width: design.get(c::NODE_BOX_SIZE_WIDTH_MIN).max(1.0),
            label_gap: design.get(c::NODE_BOX_LABEL_GAP).max(0.0),
            field_min_width: design.get(c::NODE_BOX_FIELD_SIZE_WIDTH_MIN).max(1.0),
            object_min_width: design.get(c::NODE_BOX_OBJECT_FIELD_SIZE_WIDTH_MIN).max(1.0),
            preview: Preview::resolve(design),
            sockets: sockets.map(|token| design.get(token)),
            socket_size: design.get(c::NODE_PORT_SIZE_DEFAULT).max(1.0),
            socket_border: design.get(c::NODE_PORT_BORDER_COLOR_DEFAULT),
            socket_border_width: design.get(c::NODE_PORT_BORDER_WIDTH_DEFAULT).max(0.0),
            multi_gap: design.get(c::NODE_PORT_GAP_MULTI).max(0.0),
            link: design.get(c::NODE_CABLE_COLOR_DEFAULT),
            link_invalid: design.get(c::NODE_CABLE_COLOR_INCOMPATIBLE),
            link_muted: design.get(c::NODE_CABLE_COLOR_MUTED),
            link_width: design.get(c::NODE_CABLE_WIDTH_DEFAULT).max(0.5),
            gaps: [
                design.get(c::NODE_GRAPH_LAYOUT_GAP_HORIZONTAL).max(0.0),
                design.get(c::NODE_GRAPH_LAYOUT_GAP_VERTICAL).max(0.0),
            ],
            zoom_step: f64::from(design.get(c::NODE_GRAPH_ZOOM_STEP).max(1.01)),
            pan_step: f64::from(design.get(c::NODE_GRAPH_PAN_STEP).max(1.0)),
            frame_duration: design.get(c::NODE_GRAPH_FRAME_DURATION),
            frame_easing: design.get(c::NODE_GRAPH_FRAME_EASING),
            box_fill: design.get(c::NODE_GRAPH_BOX_FILL),
            box_border: design.get(c::NODE_GRAPH_BOX_BORDER),
            cut: design.get(c::NODE_GRAPH_CUT_COLOR),
            cut_width: design.get(c::NODE_GRAPH_CUT_WIDTH).max(0.5),
            cut_dash: design.get(c::NODE_GRAPH_CUT_DASH).max(0.0),
        }
    }

    /// The header of a node of `family`, or of none.
    pub(super) const fn header(&self, family: Option<Family>) -> Color {
        match family {
            Some(family) => self.headers[family_index(family)],
            None => self.header,
        }
    }

    /// The color of the title and labels of `node`: dimmed when it is muted.
    pub(super) const fn text_of(&self, node: &Node) -> Color {
        if node.is_muted() {
            self.text_muted
        } else {
            self.text
        }
    }

    /// The color of a socket of type `ty`.
    pub(super) const fn socket(&self, ty: SocketType) -> Color {
        self.sockets[type_index(ty)]
    }
}

/// Where `family` lies among the families' colors.
const fn family_index(family: Family) -> usize {
    match family {
        Family::Document => 0,
        Family::Page => 1,
        Family::Object => 2,
        Family::Geometry => 3,
        Family::Instancing => 4,
        Family::Paint => 5,
        Family::Composition => 6,
        Family::Value => 7,
        Family::Math => 8,
        Family::Conversion => 9,
        Family::Logic => 10,
        Family::Inspection => 11,
        Family::Group => 12,
    }
}

/// Where `ty` lies among the socket types' colors.
const fn type_index(ty: SocketType) -> usize {
    match ty {
        SocketType::Bool => 0,
        SocketType::Int => 1,
        SocketType::Float => 2,
        SocketType::Vector => 3,
        SocketType::Color => 4,
        SocketType::Transform => 5,
        SocketType::Geometry => 6,
        SocketType::Paint => 7,
        SocketType::Layer => 8,
        SocketType::Coverage => 9,
        SocketType::Text => 10,
        SocketType::Enum(_) => 11,
        SocketType::Any => 12,
        SocketType::Object => 13,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every family, in the order of [`family_index`].
    const FAMILIES: [Family; 13] = [
        Family::Document,
        Family::Page,
        Family::Object,
        Family::Geometry,
        Family::Instancing,
        Family::Paint,
        Family::Composition,
        Family::Value,
        Family::Math,
        Family::Conversion,
        Family::Logic,
        Family::Inspection,
        Family::Group,
    ];

    #[test]
    fn families_and_types_have_colors_of_their_own_and_headers_stay_readable_in_every_theme() {
        let mut design = DesignSystem::new(&koebi_tokens::KOEBI).expect("Koebi's schema is valid");
        let themes: Vec<_> = design
            .themes()
            .map(|(id, theme)| (id, theme.key().to_owned()))
            .collect();
        assert!(themes.len() > 1);
        for (theme, key) in themes {
            design.set_active_theme(theme).expect("a theme of its own");
            let style = Style::resolve(&design);
            // The header's text as the text on panels, the high-contrast theme stricter.
            let needed = if key == "high-contrast" { 7.0 } else { 4.5 };
            let headers: Vec<_> = FAMILIES
                .iter()
                .map(|family| style.header(Some(*family)))
                .collect();
            for (index, color) in headers.iter().enumerate() {
                assert_eq!(family_index(FAMILIES[index]), index);
                assert!(
                    !headers[..index].contains(color),
                    "{key}: {:?}",
                    FAMILIES[index]
                );
                assert_ne!(*color, style.header, "{key}: {:?}", FAMILIES[index]);
                let ratio = style.text.contrast_ratio(*color);
                assert!(ratio >= needed, "{key}: {:?}: {ratio:.2}", FAMILIES[index]);
            }
            assert_eq!(style.header(None), style.header);
            // A muted node apart from every family, from the body and from a node not muted.
            assert!(
                !headers.contains(&style.header_muted),
                "{key}: muted header"
            );
            assert_ne!(style.header_muted, style.body, "{key}: muted header");
            assert_ne!(style.text_muted, style.text, "{key}: muted text");
            for (index, color) in style.sockets.iter().enumerate() {
                assert!(
                    !style.sockets[..index].contains(color),
                    "{key}: type {index}"
                );
            }
        }
    }
}

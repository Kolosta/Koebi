//! The Curve tool (C): curves drawn point by point with the pen, or circles across a box, its
//! variants, as Carto's curve tools did.
//!
//! - **Bézier, NURBS Path, Poly Line** draw with the pen ([`super::pen`]): a click places a
//!   point, a drag pulls a Bézier point's handles, Backspace takes the last point away, Enter or
//!   a double click keeps the curve, a click on its first point closes it, Escape or the right
//!   button take it away.
//! - **Bézier Circle, NURBS Circle** are drawn across the box from the press to the pointer, as
//!   the Shape tool draws ([`super::shape::Drawing`]): Shift makes a circle, Alt draws it from
//!   its center, a click adds it at its preset size.
//! - **Asymmetric Handles**, an option of the tool, pulls a Bézier point's handles as
//!   OpenOrienteering Mapper does.
//! - **Curves are stroked**, with the stroke new objects take (the default one when they take
//!   none), and not filled; points and corners snap as the session says.

use koebi_core::input::{CursorShape, DrawGlyph, Key, MouseButton};
use koebi_doc::{Mode, Session};
use koebi_i18n::n_;
use koebi_input::{
    ActionDef, ActionGroup, ActionKind, ButtonTrigger, Context, Hint, ModifierRule, Shortcut,
};
use koebi_ui::{IconId, Ui};

use super::pen::{self, Line, Pen};
use super::shape::{self, Drawing};
use super::{CanvasInput, Drag, Tool, ToolOption, Variant, option, variant_of};
use crate::editors::viewport::OBJECT_MODE;

/// The Curve tool's canvas: its keys apply while it is the tool.
pub(crate) const CURVE_CONTEXT: Context = Context::new("tool.curve");

/// Makes Curve the tool in use.
pub(crate) static CHOOSE: ActionDef = ActionDef {
    id: "tool.curve",
    label: n_!("Curve Tool"),
    description: n_!(
        "Clicks place the points of curves and drags pull their handles: the Curve tool."
    ),
    context: OBJECT_MODE,
    defaults: &[Shortcut::key(Key::C)],
    repeats: false,
    when: None,
    hint: None,
};

/// Places a point of the curve, or starts drawing a circle.
pub(crate) static DRAW: ActionDef = ActionDef {
    id: "tool.curve.draw",
    label: n_!("Draw Curve"),
    description: n_!(
        "Places a point of the curve where the pointer is, a drag pulling its handles; draws a \
        circle across the box from the press to the pointer."
    ),
    context: CURVE_CONTEXT,
    // Ctrl inverts the magnet, Shift and Alt shape circles: they may be held from the press on.
    defaults: &[
        Shortcut::button(MouseButton::Left, ButtonTrigger::Press).modifiers(ModifierRule::ANY)
    ],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 1)),
};

/// The Curve tool's actions, for the keymap.
pub(crate) static ACTIONS: ActionGroup = ActionGroup {
    name: n_!("Curve Tool"),
    actions: &[&CHOOSE, &DRAW],
};

/// What the tool draws, its variants in palette order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A Bézier curve, with the pen.
    Bezier,
    /// A circle of four Bézier quarters, across a box.
    BezierCircle,
    /// A NURBS curve, with the pen.
    NurbsPath,
    /// An exact NURBS circle, across a box.
    NurbsCircle,
    /// Straight lines, with the pen.
    PolyLine,
}

impl Kind {
    /// Every kind, in the order of [`VARIANTS`].
    const ALL: [Self; 5] = [
        Self::Bezier,
        Self::BezierCircle,
        Self::NurbsPath,
        Self::NurbsCircle,
        Self::PolyLine,
    ];

    /// The kind of the session's variant of the tool.
    fn of(session: &Session) -> Self {
        let chosen = variant_of(&CURVE_TOOL, session);
        VARIANTS
            .iter()
            .position(|variant| Some(variant) == chosen)
            .map_or(Self::Bezier, |index| Self::ALL[index])
    }

    /// What draws it: the pen and its line, or a box and its shape.
    const fn drawn(self) -> Result<Line, shape::Kind> {
        match self {
            Self::Bezier => Ok(Line::Bezier),
            Self::NurbsPath => Ok(Line::Nurbs),
            Self::PolyLine => Ok(Line::Poly),
            Self::BezierCircle => Err(shape::Kind::BezierCircle),
            Self::NurbsCircle => Err(shape::Kind::NurbsCircle),
        }
    }
}

/// The Curve tool's variants.
static VARIANTS: [Variant; 5] = [
    Variant {
        id: "bezier",
        name: n_!("Bézier"),
        icon: koebi_icons::curves::BEZIER,
    },
    Variant {
        id: "bezier-circle",
        name: n_!("Bézier Circle"),
        icon: koebi_icons::curves::BEZIER_CIRCLE,
    },
    Variant {
        id: "nurbs-path",
        name: n_!("NURBS Path"),
        icon: koebi_icons::curves::NURBS_PATH,
    },
    Variant {
        id: "nurbs-circle",
        name: n_!("NURBS Circle"),
        icon: koebi_icons::curves::NURBS_CIRCLE,
    },
    Variant {
        id: "poly-line",
        name: n_!("Poly Line"),
        icon: koebi_icons::curves::POLY_LINE,
    },
];

/// Pulls a Bézier point's handles as OpenOrienteering Mapper does.
pub(crate) static ASYMMETRIC: ToolOption = ToolOption {
    id: "curve.asymmetric",
    name: n_!("Asymmetric Handles"),
    description: n_!(
        "A drag pulls the handle ahead; the one behind keeps its line, a third of the way back \
        to the previous point, as OpenOrienteering Mapper draws."
    ),
};

/// The Curve tool's options.
static OPTIONS: [ToolOption; 1] = [ASYMMETRIC];

/// The Curve tool.
#[derive(Debug)]
pub(crate) struct CurveTool;

/// The Curve tool, as the registry lists it.
pub(crate) static CURVE_TOOL: CurveTool = CurveTool;

impl Tool for CurveTool {
    fn id(&self) -> &'static str {
        "curve"
    }

    fn name(&self) -> &'static str {
        n_!("Curve")
    }

    fn icon(&self) -> IconId {
        koebi_icons::curves::BEZIER
    }

    fn action(&self) -> &'static ActionDef {
        &CHOOSE
    }

    fn modes(&self) -> &'static [Mode] {
        &[Mode::Object]
    }

    fn context(&self) -> Context {
        CURVE_CONTEXT
    }

    fn group(&self) -> u8 {
        1
    }

    fn variants(&self) -> &'static [Variant] {
        &VARIANTS
    }

    fn options(&self) -> &'static [ToolOption] {
        &OPTIONS
    }

    fn cursor(&self, session: &Session) -> Option<CursorShape> {
        Some(CursorShape::Draw(match Kind::of(session).drawn() {
            Ok(_) => DrawGlyph::Curve,
            Err(circle) => circle.glyph(),
        }))
    }

    fn canvas(&self, ui: &mut Ui<'_>, canvas: &mut CanvasInput<'_>) {
        let cursor = self
            .cursor(canvas.session)
            .unwrap_or(CursorShape::Crosshair);
        // A curve or a circle being drawn takes the canvas's input until it ends.
        match canvas.memory.drag.take() {
            Some(Drag::Pen(pen)) => {
                canvas.memory.drag = pen::going(ui, canvas, pen, cursor, false);
                return;
            }
            Some(drag @ Drag::Shape(_)) => {
                canvas.memory.drag = shape::dragged(ui, canvas, drag);
                return;
            }
            // Another tool's drags end when it is no longer the tool.
            Some(_) | None => {}
        }
        let (area, blocked) = (canvas.area, canvas.blocked);
        let Some(at) = ui
            .press_position()
            .filter(|at| area.contains(*at) && !blocked.contains(*at) && ui.pointer_is_free())
            .filter(|_| ui.triggered(&DRAW))
        else {
            return;
        };
        let invert = ui.input().modifiers().ctrl();
        canvas.memory.drag = match Kind::of(canvas.session).drawn() {
            Ok(line) => {
                let asymmetric = option(canvas.session, &ASYMMETRIC);
                let press = (at, ui.input().time());
                Pen::start(canvas, (self.id(), &DRAW), line, press, asymmetric, invert)
                    .and_then(|pen| pen::going(ui, canvas, Box::new(pen), cursor, true))
            }
            Err(circle) => {
                let drawing = Drawing::new(canvas, at, invert, circle);
                shape::dragged(ui, canvas, Drag::Shape(Box::new(drawing)))
            }
        };
    }

    fn draw(&self, ui: &mut Ui<'_>, canvas: &CanvasInput<'_>) {
        match &canvas.memory.drag {
            Some(Drag::Pen(pen)) => pen.draw(ui.scene(), canvas),
            Some(Drag::Shape(drawing)) => drawing.draw(ui, canvas),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use koebi_doc::ops;

    use super::*;
    use crate::tools::choose_variant;

    #[test]
    fn each_variant_draws_with_the_pen_or_across_a_box() {
        let (document, _) = ops::new_document().unwrap();
        let mut session = Session::new(document);
        let drawn: Vec<_> = (0..VARIANTS.len())
            .map(|index| {
                choose_variant(&mut session, &CURVE_TOOL, index);
                Kind::of(&session).drawn()
            })
            .collect();
        assert_eq!(
            drawn,
            [
                Ok(Line::Bezier),
                Err(shape::Kind::BezierCircle),
                Ok(Line::Nurbs),
                Err(shape::Kind::NurbsCircle),
                Ok(Line::Poly),
            ]
        );
        // The pointer shows a curve, or the circle drawn across a box.
        assert_eq!(
            CURVE_TOOL.cursor(&session),
            Some(CursorShape::Draw(DrawGlyph::Curve))
        );
        choose_variant(&mut session, &CURVE_TOOL, 3);
        assert_eq!(
            CURVE_TOOL.cursor(&session),
            Some(CursorShape::Draw(DrawGlyph::Ellipse))
        );
        // Asymmetric handles are off until turned on.
        assert!(!option(&session, &ASYMMETRIC));
        crate::tools::set_option(&mut session, &ASYMMETRIC, true);
        assert!(option(&session, &ASYMMETRIC));
    }
}

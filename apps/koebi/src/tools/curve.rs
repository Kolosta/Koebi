//! The Curve tool (C): curves drawn point by point with the pen, circles across a box, or
//! curves drawn by hand, its variants.
//!
//! - **Bézier, NURBS Path, Poly Line** draw with the pen ([`super::pen`]): a click places a
//!   point, a drag pulls a Bézier point's handles, Backspace takes the last point away, Enter or
//!   a double click keeps the curve, a click on its first point closes it, Escape or the right
//!   button take it away.
//! - **Bézier Circle, NURBS Circle** are drawn across the box from the press to the pointer, as
//!   the Shape tool draws ([`super::shape::Drawing`]): Shift makes a circle, Alt draws it from
//!   its center, a click adds it at its preset size.
//! - **Free** draws by hand ([`super::freehand`]): the pointer's path while the button is down,
//!   fitted with a few Bézier cubics, closed when released where it started.
//! - **Asymmetric Handles**, an option of the tool, pulls a Bézier point's handle ahead while
//!   the one behind keeps its line, a third of the way back to the previous point.
//! - **Curves are stroked**, with the stroke new objects take (the default one when they take
//!   none), and not filled; points and corners snap as the session says, except by hand.
//! - **In Edit mode** every variant draws into the paths edited ([`super::host`]): the pen,
//!   pressed on a point of one, goes on from it or branches from it; a curve started elsewhere,
//!   a circle or a curve by hand is a new subpath.

use koebi_core::input::{CursorShape, DrawGlyph, Key, MouseButton};
use koebi_doc::{Mode, Session};
use koebi_i18n::n_;
use koebi_input::{
    ActionDef, ActionGroup, ActionKind, ButtonTrigger, Context, Hint, ModifierRule, Shortcut,
};
use koebi_ui::{IconId, Ui};

use super::follow;
use super::freehand::{self, Freehand};
use super::pen::{self, Line, Pen};
use super::shape::{self, Drawing};
use super::{CanvasInput, Drag, Tool, ToolOption, Variant, option, variant_of};
use crate::editors::viewport::VIEWPORT;

/// The Curve tool's canvas: its keys apply while it is the tool.
pub(crate) const CURVE_CONTEXT: Context = Context::new("tool.curve");

/// Makes Curve the tool in use.
pub(crate) static CHOOSE: ActionDef = ActionDef {
    id: "tool.curve",
    label: n_!("Curve Tool"),
    description: n_!(
        "Clicks place the points of curves and drags pull their handles, or draw by hand: the \
        Curve tool."
    ),
    context: VIEWPORT,
    defaults: &[Shortcut::key(Key::C)],
    repeats: false,
    when: None,
    hint: None,
};

/// Places a point of the curve, or starts drawing a circle or a curve by hand.
pub(crate) static DRAW: ActionDef = ActionDef {
    id: "tool.curve.draw",
    label: n_!("Draw Curve"),
    description: n_!(
        "Places a point of the curve where the pointer is, a drag pulling its handles; draws a \
        circle across the box from the press to the pointer, or a curve by hand."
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
    /// A curve drawn by hand.
    Free,
}

/// How a curve is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drawn {
    /// Point by point, with the pen.
    Pen(Line),
    /// Across a box, as the Shape tool draws.
    Box(shape::Kind),
    /// By hand.
    Hand,
}

impl Kind {
    /// Every kind, in the order of [`VARIANTS`].
    const ALL: [Self; 6] = [
        Self::Bezier,
        Self::BezierCircle,
        Self::NurbsPath,
        Self::NurbsCircle,
        Self::PolyLine,
        Self::Free,
    ];

    /// The kind of the session's variant of the tool.
    fn of(session: &Session) -> Self {
        let chosen = variant_of(&CURVE_TOOL, session);
        VARIANTS
            .iter()
            .position(|variant| Some(variant) == chosen)
            .map_or(Self::Bezier, |index| Self::ALL[index])
    }

    /// How it is drawn.
    const fn drawn(self) -> Drawn {
        match self {
            Self::Bezier => Drawn::Pen(Line::Bezier),
            Self::NurbsPath => Drawn::Pen(Line::Nurbs),
            Self::PolyLine => Drawn::Pen(Line::Poly),
            Self::BezierCircle => Drawn::Box(shape::Kind::BezierCircle),
            Self::NurbsCircle => Drawn::Box(shape::Kind::NurbsCircle),
            Self::Free => Drawn::Hand,
        }
    }
}

/// The Curve tool's variants.
static VARIANTS: [Variant; 6] = [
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
    Variant {
        id: "free",
        name: n_!("Free"),
        icon: koebi_icons::curves::FREE,
    },
];

/// The variant drawing by hand, as the Add menu chooses it.
pub(crate) const FREE: usize = 5;

/// Pulls a Bézier point's handle ahead, the one behind a third of the way back on its line.
pub(crate) static ASYMMETRIC: ToolOption = ToolOption {
    id: "curve.asymmetric",
    name: n_!("Asymmetric Handles"),
    description: n_!(
        "A drag pulls the handle ahead; the one behind keeps its line, a third of the way back \
        to the previous point."
    ),
};

/// The Curve tool's options, the Shape tool's too: its Free draws with the pen.
pub(crate) static OPTIONS: [ToolOption; 1] = [ASYMMETRIC];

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
        &[Mode::Object, Mode::Edit]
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
            Drawn::Pen(_) => DrawGlyph::Curve,
            Drawn::Box(circle) => circle.glyph(),
            Drawn::Hand => DrawGlyph::Freehand,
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
            Some(Drag::Freehand(free)) => {
                canvas.memory.drag = freehand::going(ui, canvas, free);
                return;
            }
            // Another tool's drags end when it is no longer the tool.
            Some(_) | None => {}
        }
        // Shift aims the pen at the drawing's curves from its first point on.
        canvas.memory.aimed = match Kind::of(canvas.session).drawn() {
            Drawn::Pen(line) if line.follows() => follow::aimed(ui, canvas, None),
            Drawn::Pen(_) | Drawn::Box(_) | Drawn::Hand => None,
        };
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
            Drawn::Pen(line) => {
                let asymmetric = option(canvas.session, &ASYMMETRIC);
                // In Edit mode, a press on a point of a path edited goes on or branches from it.
                let from = (canvas.session.mode() == Mode::Edit && canvas.memory.aimed.is_none())
                    .then(|| {
                        let reach = canvas.style.anchors.reach;
                        let selection = canvas.session.selection();
                        canvas
                            .elements
                            .pick_point(selection, canvas.to_screen, at, reach)
                    })
                    .flatten();
                let press = (at, ui.input().time(), from);
                Pen::start(canvas, (self.id(), &DRAW), line, press, asymmetric, invert)
                    .and_then(|pen| pen::going(ui, canvas, Box::new(pen), cursor, true))
            }
            Drawn::Box(circle) => {
                let drawing = Drawing::new(canvas, at, invert, circle);
                shape::dragged(ui, canvas, Drag::Shape(Box::new(drawing)))
            }
            Drawn::Hand => Freehand::start(canvas, self.id(), at)
                .and_then(|free| freehand::going(ui, canvas, Box::new(free))),
        };
    }

    fn draw(&self, ui: &mut Ui<'_>, canvas: &CanvasInput<'_>) {
        match &canvas.memory.drag {
            Some(Drag::Pen(pen)) => pen.draw(ui.scene(), canvas),
            Some(Drag::Shape(drawing)) => drawing.draw(ui, canvas),
            Some(Drag::Freehand(free)) => free.draw(ui.scene(), canvas),
            Some(_) => {}
            None => {
                if let Some(hit) = &canvas.memory.aimed {
                    let at = (canvas.to_screen)(hit.point);
                    follow::diamond(ui.scene(), at, &canvas.style.pen);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use koebi_doc::ops;

    use super::*;
    use crate::tools::choose_variant;

    #[test]
    fn each_variant_draws_with_the_pen_across_a_box_or_by_hand() {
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
                Drawn::Pen(Line::Bezier),
                Drawn::Box(shape::Kind::BezierCircle),
                Drawn::Pen(Line::Nurbs),
                Drawn::Box(shape::Kind::NurbsCircle),
                Drawn::Pen(Line::Poly),
                Drawn::Hand,
            ]
        );
        assert_eq!(VARIANTS[FREE].id, "free");
        // The pointer shows a curve, the circle drawn across a box, or a hand's loop.
        choose_variant(&mut session, &CURVE_TOOL, 4);
        assert_eq!(
            CURVE_TOOL.cursor(&session),
            Some(CursorShape::Draw(DrawGlyph::Curve))
        );
        choose_variant(&mut session, &CURVE_TOOL, 3);
        assert_eq!(
            CURVE_TOOL.cursor(&session),
            Some(CursorShape::Draw(DrawGlyph::Ellipse))
        );
        choose_variant(&mut session, &CURVE_TOOL, FREE);
        assert_eq!(
            CURVE_TOOL.cursor(&session),
            Some(CursorShape::Draw(DrawGlyph::Freehand))
        );
        // Asymmetric handles are off until turned on.
        assert!(!option(&session, &ASYMMETRIC));
        crate::tools::set_option(&mut session, &ASYMMETRIC, true);
        assert!(option(&session, &ASYMMETRIC));
    }
}

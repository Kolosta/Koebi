//! The Add menu, as Blender's: shapes and curves added at the 2D cursor. Shift+A opens it over
//! the canvas in Object mode; the canvas's context menu holds it as *Add ▸*.
//!
//! - **Shapes:** a rectangle, an ellipse or a triangle, 160 × 160 px as a click of the Shape
//!   tool adds them, in the style new objects take.
//! - **Curves:** a Bézier curve, a Bézier circle, a NURBS path, a NURBS circle or a poly line,
//!   as wide, stroked with the style's stroke (the default stroke when it has none) and not
//!   filled: curves to reshape in Edit mode.
//! - **Where:** centered on the 2D cursor once it was placed, on the middle of the active page
//!   otherwise. The object is selected alone and active, one undo step with its adding.
//! - **Free**, last of each group, adds nothing: it chooses the Shape tool's Free variant, to
//!   draw a shape point by point, or the Curve tool's, to draw a curve by hand: the Add menu
//!   starts the pen.
//! - **Modules:** the document's module may leave the core's items out (ADR 0033): then the
//!   menu is empty, and Shift+A opens nothing. A Free item goes with its tool when the module
//!   leaves the tool out.

use koebi_core::input::{Key, ModifierKey};
use koebi_doc::ops::{self, OpError, Shape};
use koebi_doc::session::DefaultStyle;
use koebi_doc::{NodeId, Session};
use koebi_geom::{Anchor, NurbsKnots, Path, Point, Spline, Subpath, Vector};
use koebi_i18n::{n_, tr};
use koebi_input::{ActionDef, ActionKind, Hint, Shortcut};
use koebi_ui::{IconId, MenuItem};

use super::OBJECT_MODE;
use crate::modules::Capabilities;
use crate::tools::shape::{PRESET, triangle};
use crate::tools::{self, Tool, curve, shape};

/// Opens the Add menu where the pointer is.
pub(crate) static ADD: ActionDef = ActionDef {
    id: "object.add",
    label: n_!("Add"),
    description: n_!(
        "Opens the Add menu where the pointer is: shapes and curves, added at the 2D cursor."
    ),
    context: OBJECT_MODE,
    defaults: &[Shortcut::key(Key::A).with(ModifierKey::Shift)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 6)),
};

/// What the Add menu adds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Added {
    /// A rectangle node.
    Rectangle,
    /// An ellipse node.
    Ellipse,
    /// A triangle: a path of three corners.
    Triangle,
    /// An open Bézier curve of two anchors.
    Bezier,
    /// A circle of four Bézier quarters.
    BezierCircle,
    /// An open NURBS curve of four control points.
    NurbsPath,
    /// An exact NURBS circle.
    NurbsCircle,
    /// Straight segments between four points.
    PolyLine,
}

impl Added {
    /// The shapes, in the menu's order.
    pub(crate) const SHAPES: [Self; 3] = [Self::Rectangle, Self::Ellipse, Self::Triangle];

    /// The curves, in the menu's order.
    pub(crate) const CURVES: [Self; 5] = [
        Self::Bezier,
        Self::BezierCircle,
        Self::NurbsPath,
        Self::NurbsCircle,
        Self::PolyLine,
    ];

    /// Its name in the menu (a message to translate).
    const fn name(self) -> &'static str {
        match self {
            Self::Rectangle => n_!("Rectangle"),
            Self::Ellipse => n_!("Ellipse"),
            Self::Triangle => n_!("Triangle"),
            Self::Bezier => n_!("Bézier"),
            Self::BezierCircle => n_!("Bézier Circle"),
            Self::NurbsPath => n_!("NURBS Path"),
            Self::NurbsCircle => n_!("NURBS Circle"),
            Self::PolyLine => n_!("Poly Line"),
        }
    }

    /// The name of the step that adds it.
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Rectangle => n_!("Add rectangle"),
            Self::Ellipse => n_!("Add ellipse"),
            Self::Triangle => n_!("Add triangle"),
            Self::Bezier => n_!("Add Bézier curve"),
            Self::BezierCircle => n_!("Add Bézier circle"),
            Self::NurbsPath => n_!("Add NURBS path"),
            Self::NurbsCircle => n_!("Add NURBS circle"),
            Self::PolyLine => n_!("Add poly line"),
        }
    }

    /// Its icon in the menu.
    const fn icon(self) -> IconId {
        match self {
            Self::Rectangle => koebi_icons::shapes::RECTANGLE,
            Self::Ellipse => koebi_icons::shapes::ELLIPSE,
            Self::Triangle => koebi_icons::shapes::TRIANGLE,
            Self::Bezier => koebi_icons::curves::BEZIER,
            Self::BezierCircle => koebi_icons::curves::BEZIER_CIRCLE,
            Self::NurbsPath => koebi_icons::curves::NURBS_PATH,
            Self::NurbsCircle => koebi_icons::curves::NURBS_CIRCLE,
            Self::PolyLine => koebi_icons::curves::POLY_LINE,
        }
    }

    /// Whether it is a curve: stroked, not filled.
    const fn is_curve(self) -> bool {
        !matches!(self, Self::Rectangle | Self::Ellipse | Self::Triangle)
    }

    /// Its geometry, centered on the origin within a square of [`PRESET`].
    pub(crate) fn shape(self) -> Shape {
        let half = PRESET * 0.5;
        let square = Vector::new(PRESET, PRESET);
        match self {
            Self::Rectangle => Shape::Rectangle(square),
            Self::Ellipse => Shape::Ellipse(square * 0.5),
            Self::Triangle => Shape::Path(triangle(square)),
            Self::Bezier => Shape::Path(open(
                [
                    Anchor::symmetric(Point::new(-half, half * 0.5), Vector::new(0.0, -half)),
                    Anchor::symmetric(Point::new(half, -half * 0.5), Vector::new(0.0, -half)),
                ],
                Spline::Bezier,
            )),
            Self::BezierCircle => Shape::Path(Path::ellipse(Point::ORIGIN, square * 0.5)),
            Self::NurbsPath => Shape::Path(open(
                [
                    Point::new(-half, half * 0.5),
                    Point::new(-half / 3.0, -half),
                    Point::new(half / 3.0, half),
                    Point::new(half, -half * 0.5),
                ]
                .map(Anchor::corner),
                Spline::Nurbs {
                    order: 4,
                    knots: NurbsKnots {
                        endpoint: true,
                        bezier: false,
                    },
                },
            )),
            Self::NurbsCircle => Shape::Path(Path::exact_ellipse(Point::ORIGIN, square * 0.5)),
            Self::PolyLine => Shape::Path(open(
                [
                    Point::new(-half, half * 0.6),
                    Point::new(-half / 3.0, -half * 0.6),
                    Point::new(half / 3.0, half * 0.6),
                    Point::new(half, -half * 0.6),
                ]
                .map(Anchor::corner),
                Spline::Poly,
            )),
        }
    }

    /// How it is painted, from the style new objects take: a curve keeps the stroke alone, the
    /// default one when the style has none.
    pub(crate) fn style(self, style: DefaultStyle) -> DefaultStyle {
        if self.is_curve() {
            tools::stroked(style)
        } else {
            style
        }
    }
}

/// An open path of `anchors`, drawn as `spline` says.
fn open<const N: usize>(anchors: [Anchor; N], spline: Spline) -> Path {
    Path {
        subpaths: vec![Subpath {
            anchors: anchors.to_vec(),
            closed: false,
            spline,
        }],
    }
}

/// What an item of the Add menu does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    /// Adds an object.
    Add(Added),
    /// Chooses the Shape tool's Free variant, to draw a shape point by point.
    FreeShape,
    /// Chooses the Curve tool's Free variant, to draw a curve by hand.
    FreeCurve,
}

/// An entry of the Add menu: a group's title, or an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entry {
    /// A group's title (a message to translate).
    Title(&'static str),
    /// An item, by what it does.
    Item(Choice),
}

/// The most entries the Add menu has.
pub(crate) const ITEMS: usize = 2 + Added::SHAPES.len() + Added::CURVES.len() + 2;

/// The core's entries: the shapes, then the curves, each group under its title and ending with
/// its Free.
const ENTRIES: [Entry; ITEMS] = [
    Entry::Title(n_!("Shapes")),
    Entry::Item(Choice::Add(Added::Rectangle)),
    Entry::Item(Choice::Add(Added::Ellipse)),
    Entry::Item(Choice::Add(Added::Triangle)),
    Entry::Item(Choice::FreeShape),
    Entry::Title(n_!("Curves")),
    Entry::Item(Choice::Add(Added::Bezier)),
    Entry::Item(Choice::Add(Added::BezierCircle)),
    Entry::Item(Choice::Add(Added::NurbsPath)),
    Entry::Item(Choice::Add(Added::NurbsCircle)),
    Entry::Item(Choice::Add(Added::PolyLine)),
    Entry::Item(Choice::FreeCurve),
];

/// The Add menu the document's module offers: the core's entries it keeps, in their order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AddMenu {
    /// Its entries, the first `len` of them: the rest is left over.
    entries: [Entry; ITEMS],
    /// How many it has.
    len: usize,
}

impl AddMenu {
    /// The menu of a document whose module offers `capabilities`: empty without the core's
    /// items, each Free item kept with its tool.
    pub(crate) fn offered(capabilities: Capabilities) -> Self {
        let mut menu = Self {
            entries: ENTRIES,
            len: 0,
        };
        if !capabilities.has_core_add_items {
            return menu;
        }
        for entry in ENTRIES {
            let is_offered = match entry {
                Entry::Item(Choice::FreeShape) => capabilities.offers_tool(shape::SHAPE_TOOL.id()),
                Entry::Item(Choice::FreeCurve) => capabilities.offers_tool(curve::CURVE_TOOL.id()),
                Entry::Title(_) | Entry::Item(Choice::Add(_)) => true,
            };
            if is_offered {
                menu.entries[menu.len] = entry;
                menu.len += 1;
            }
        }
        menu
    }

    /// Whether it has nothing to add: Shift+A opens nothing.
    pub(crate) const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Its items, written into `out`.
    pub(crate) fn items<'a>(
        &self,
        out: &'a mut [MenuItem<'static>; ITEMS],
    ) -> &'a [MenuItem<'static>] {
        for (item, entry) in out.iter_mut().zip(&self.entries[..self.len]) {
            *item = Self::item(*entry);
        }
        &out[..self.len]
    }

    /// The item of `entry`.
    fn item(entry: Entry) -> MenuItem<'static> {
        match entry {
            Entry::Title(title) => MenuItem::Title(tr(title)),
            Entry::Item(Choice::Add(added)) => {
                MenuItem::action(tr(added.name())).icon(added.icon())
            }
            Entry::Item(Choice::FreeShape) => MenuItem::action(tr("Free"))
                .icon(koebi_icons::shapes::FREE)
                .tooltip(tr(
                    "Chooses the Shape tool, to draw a shape point by point.",
                )),
            Entry::Item(Choice::FreeCurve) => MenuItem::action(tr("Free"))
                .icon(koebi_icons::curves::FREE)
                .tooltip(tr("Chooses the Curve tool, to draw a curve by hand.")),
        }
    }

    /// How many items it has.
    #[cfg(test)]
    pub(crate) const fn len(&self) -> usize {
        self.len
    }

    /// What its item `index` does: nothing for a title.
    pub(crate) fn chosen(&self, index: usize) -> Option<Choice> {
        match self.entries[..self.len].get(index) {
            Some(Entry::Item(choice)) => Some(*choice),
            Some(Entry::Title(_)) | None => None,
        }
    }
}

/// Does what the Add menu's `choice` says: adds its object ([`add`]), at `middle` when the 2D
/// cursor was not placed, or chooses a tool's Free variant.
pub(crate) fn pick(session: &mut Session, choice: Choice, middle: Point) {
    match choice {
        Choice::Add(added) => {
            if let Err(error) = add(session, added, middle) {
                koebi_core::warn!("the Add menu could not add {added:?}: {error:?}");
            }
        }
        Choice::FreeShape => tools::choose_variant(session, &shape::SHAPE_TOOL, shape::FREE),
        Choice::FreeCurve => tools::choose_variant(session, &curve::CURVE_TOOL, curve::FREE),
    }
}

/// Adds `added` on the active page: at the 2D cursor once it was placed, at `middle` (the
/// active page's) otherwise; selected alone and active, as one step. Returns the object.
///
/// # Errors
///
/// While a gesture is in progress, or when the document has no page.
pub(crate) fn add(
    session: &mut Session,
    added: Added,
    middle: Point,
) -> Result<NodeId, koebi_doc::session::RunError<OpError>> {
    let style = added.style(session.context().style);
    let cursor = session.context().cursor;
    let at = if cursor.placed {
        cursor.position
    } else {
        middle
    };
    session.run(added.label(), |document| {
        let page = ops::active_page(document).ok_or(OpError::Customized("no page"))?;
        let stack = ops::page_stack(document, page).ok_or(OpError::Customized("no page"))?;
        let object = ops::add_styled_shape(document, stack, added.shape(), &style)?;
        ops::set_location(document, object, at - Point::ORIGIN)?;
        let mut selection = document.selection().clone();
        selection.clear();
        selection.select(object);
        document.select(selection, n_!("Select"));
        Ok(object)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_lists_the_shapes_then_the_curves_under_their_titles() {
        let menu = AddMenu::offered(Capabilities::CORE);
        assert_eq!(menu.len(), ITEMS);
        let mut items = [MenuItem::Separator; ITEMS];
        let items = menu.items(&mut items);
        assert!(matches!(items[0], MenuItem::Title(_)));
        assert!(matches!(items[5], MenuItem::Title(_)));
        let all: Vec<Option<Choice>> = (0..ITEMS).map(|index| menu.chosen(index)).collect();
        assert_eq!(
            all,
            [
                None,
                Some(Choice::Add(Added::Rectangle)),
                Some(Choice::Add(Added::Ellipse)),
                Some(Choice::Add(Added::Triangle)),
                Some(Choice::FreeShape),
                None,
                Some(Choice::Add(Added::Bezier)),
                Some(Choice::Add(Added::BezierCircle)),
                Some(Choice::Add(Added::NurbsPath)),
                Some(Choice::Add(Added::NurbsCircle)),
                Some(Choice::Add(Added::PolyLine)),
                Some(Choice::FreeCurve),
            ]
        );
        assert_eq!(menu.chosen(ITEMS), None);
    }

    #[test]
    fn a_module_leaves_out_the_core_s_items_or_a_free_item_with_its_tool() {
        // Without the core's items, nothing: Shift+A opens nothing.
        let none = AddMenu::offered(Capabilities {
            has_core_add_items: false,
            ..Capabilities::CORE
        });
        assert!(none.is_empty());
        assert_eq!(none.chosen(1), None);
        // Without the Shape tool, the shapes end without their Free.
        let menu = AddMenu::offered(Capabilities {
            hidden_tools: &["shape"],
            ..Capabilities::CORE
        });
        assert_eq!(menu.len(), ITEMS - 1);
        let mut items = [MenuItem::Separator; ITEMS];
        assert_eq!(menu.items(&mut items).len(), ITEMS - 1);
        assert!(matches!(items[4], MenuItem::Title(_)));
        let choices: Vec<Choice> = (0..menu.len())
            .filter_map(|index| menu.chosen(index))
            .collect();
        assert!(!choices.contains(&Choice::FreeShape));
        assert_eq!(choices.last(), Some(&Choice::FreeCurve));
        // Without the Curve tool, the curves end without theirs.
        let menu = AddMenu::offered(Capabilities {
            hidden_tools: &["curve"],
            ..Capabilities::CORE
        });
        assert_eq!(menu.len(), ITEMS - 1);
        assert_eq!(
            menu.chosen(menu.len() - 1),
            Some(Choice::Add(Added::PolyLine))
        );
    }

    #[test]
    fn free_chooses_the_shape_or_curve_tools_free_variant() {
        let (document, _) = ops::new_document().unwrap();
        let mut session = Session::new(document);
        let objects = session.document().graph().nodes().count();
        let current = |session: &Session| tools::current(session, Capabilities::CORE).map(Tool::id);
        pick(&mut session, Choice::FreeShape, Point::ORIGIN);
        assert_eq!(current(&session), Some("shape"));
        assert_eq!(session.context().tools.variant("shape"), Some("free"));
        pick(&mut session, Choice::FreeCurve, Point::ORIGIN);
        assert_eq!(current(&session), Some("curve"));
        assert_eq!(session.context().tools.variant("curve"), Some("free"));
        // Nothing was added, and nothing can be undone.
        assert_eq!(session.document().graph().nodes().count(), objects);
        assert_eq!(session.document().undo_labels().count(), 0);
    }

    /// The bounds of `shape`, centered on the origin.
    fn bounds(shape: &Shape) -> koebi_geom::Rect {
        let around =
            |half: Vector| koebi_geom::Rect::new(Point::ORIGIN - half, Point::ORIGIN + half);
        match shape {
            Shape::Rectangle(size) => around(*size * 0.5),
            Shape::Ellipse(radii) => around(*radii),
            Shape::Triangle(radius) => around(Vector::new(*radius, *radius)),
            Shape::Path(path) => path.contours().bounds(),
        }
    }

    #[test]
    fn each_addition_fills_the_preset_square_and_curves_are_only_stroked() {
        let half = PRESET * 0.5;
        let slack = 1e-9;
        for added in Added::SHAPES.into_iter().chain(Added::CURVES) {
            let bounds = bounds(&added.shape());
            // Within the square, as wide as it.
            assert!(
                bounds.min.x >= -half - slack
                    && bounds.max.x <= half + slack
                    && bounds.min.y >= -half - slack
                    && bounds.max.y <= half + slack,
                "{added:?}: {bounds:?}"
            );
            assert!(
                (bounds.width() - PRESET).abs() < slack,
                "{added:?}: {bounds:?}"
            );
            let style = added.style(DefaultStyle {
                fill: Some(koebi_core::LinearRgba::new(1.0, 0.0, 0.0, 1.0)),
                stroke: None,
            });
            assert_eq!(style.fill.is_none(), added.is_curve(), "{added:?}");
            assert_eq!(style.stroke.is_some(), added.is_curve(), "{added:?}");
        }
    }

    #[test]
    fn an_addition_lands_on_the_cursor_or_the_page_selected_as_one_step() {
        let (document, _) = ops::new_document().unwrap();
        let mut session = Session::new(document);
        let middle = Point::new(148.5, 105.0);
        let location = |session: &Session, object| {
            koebi_doc::transforms::local(session.document().graph(), object)
                .unwrap()
                .location
        };
        // Before the cursor was placed: the page's middle.
        let first = add(&mut session, Added::NurbsCircle, middle).unwrap();
        assert_eq!(location(&session, first), middle - Point::ORIGIN);
        // Then the cursor.
        let at = Point::new(40.0, 30.0);
        crate::cursor_2d::place(&mut session, at);
        let second = add(&mut session, Added::Triangle, middle).unwrap();
        assert_eq!(location(&session, second), at - Point::ORIGIN);
        let document = session.document();
        assert_eq!(document.selection().objects(), [second]);
        assert_eq!(document.selection().active(), Some(second));
        assert_eq!(
            document.undo_labels().collect::<Vec<_>>(),
            ["Add NURBS circle", "Add triangle"]
        );
        // Undone, the selection goes back with the object.
        assert!(session.undo().unwrap());
        assert_eq!(session.document().selection().objects(), [first]);
        // During a gesture, nothing is added.
        session.begin(koebi_doc::session::Owner(9), "Move").unwrap();
        assert!(add(&mut session, Added::Rectangle, middle).is_err());
    }
}

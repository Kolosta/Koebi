//! What editors show of an object's kind ([`ObjectKind`]): its icon and its name, by the
//! object's own kind, or for a path object by what makes its geometry. The Outliner's rows and
//! the Properties editor's header show the same.

use koebi_doc::kinds::{ellipse, group_object, instance_object, polygon, rectangle};
use koebi_doc::{Document, NodeId, ops};
use koebi_i18n::{n_, tr};
use koebi_icons::IconId;

/// The kind of an object, as editors show it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ObjectKind {
    /// A group object.
    Group,
    /// An instance object.
    Instance,
    /// A path object made by a rectangle.
    Rectangle,
    /// A path object made by an ellipse.
    Ellipse,
    /// A path object made by a polygon.
    Polygon,
    /// A path object of its own points.
    Path,
}

impl ObjectKind {
    /// The kind of `node` when it is an object, `None` when it is not.
    pub(crate) fn of(doc: &Document, node: NodeId) -> Option<Self> {
        Some(match ops::type_of(doc, node)? {
            id if id == group_object::KIND.id => Self::Group,
            id if id == instance_object::KIND.id => Self::Instance,
            id if id == rectangle::KIND.id => Self::Rectangle,
            id if id == ellipse::KIND.id => Self::Ellipse,
            id if id == polygon::KIND.id => Self::Polygon,
            _ => Self::Path,
        })
    }

    /// Its icon.
    pub(crate) const fn icon(self) -> IconId {
        match self {
            Self::Group => koebi_icons::objects::SHAPE_CATEGORY,
            Self::Instance => koebi_icons::actions::NEW_INSTANCE,
            Self::Rectangle => koebi_icons::shapes::RECTANGLE,
            Self::Ellipse => koebi_icons::shapes::ELLIPSE,
            Self::Polygon => koebi_icons::shapes::TRIANGLE,
            Self::Path => koebi_icons::curves::BEZIER,
        }
    }

    /// Its name, translated.
    pub(crate) fn name(self) -> &'static str {
        tr(match self {
            Self::Group => n_!("Group"),
            Self::Instance => n_!("Instance"),
            Self::Rectangle => n_!("Rectangle"),
            Self::Ellipse => n_!("Ellipse"),
            Self::Polygon => n_!("Polygon"),
            Self::Path => n_!("Path"),
        })
    }
}

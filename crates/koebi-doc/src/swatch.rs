//! Swatches: the document's named colors, outside the graph (ADR 0028), kept in the `SWAT`
//! section of its file (ADR 0031).
//!
//! A paint's color follows a swatch through a *Swatch* node ([`crate::kinds::swatch`]) linked
//! into its color input: changing the swatch recolors every paint following it. The input
//! keeps the swatch's color as its own value, which shows if the link goes. Swatches keep the
//! order the user gave them: the order palettes show them in.

use koebi_core::LinearRgba;

/// A swatch's id, never reused within a document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SwatchId(pub u64);

/// A named color of a document.
#[derive(Clone, Debug, PartialEq)]
pub struct Swatch {
    /// Its id.
    pub id: SwatchId,
    /// Its name.
    pub name: String,
    /// Its color, linear and straight.
    pub color: LinearRgba,
}

impl Swatch {
    /// A swatch of `color` named `name`.
    pub fn new(id: SwatchId, name: impl Into<String>, color: LinearRgba) -> Self {
        Self {
            id,
            name: name.into(),
            color,
        }
    }
}

/// The swatches of a document, in their order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Swatches {
    swatches: Vec<Swatch>,
}

impl Swatches {
    /// The swatch `id`.
    pub fn get(&self, id: SwatchId) -> Option<&Swatch> {
        self.swatches.iter().find(|swatch| swatch.id == id)
    }

    /// Every swatch, in order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &Swatch> {
        self.swatches.iter()
    }

    /// How many there are.
    pub const fn len(&self) -> usize {
        self.swatches.len()
    }

    /// Whether there are none.
    pub const fn is_empty(&self) -> bool {
        self.swatches.is_empty()
    }

    /// Where swatch `id` lies in the order.
    pub fn position(&self, id: SwatchId) -> Option<usize> {
        self.swatches.iter().position(|swatch| swatch.id == id)
    }

    /// Puts `swatch` at `position` (past the end: last); `false`, changing nothing, when its id
    /// is taken.
    pub(crate) fn insert(&mut self, position: usize, swatch: Swatch) -> bool {
        if self.get(swatch.id).is_some() {
            return false;
        }
        let position = position.min(self.swatches.len());
        self.swatches.insert(position, swatch);
        true
    }

    /// Removes swatch `id`; returns it with the place it had.
    pub(crate) fn remove(&mut self, id: SwatchId) -> Option<(usize, Swatch)> {
        let position = self.position(id)?;
        Some((position, self.swatches.remove(position)))
    }

    pub(crate) fn get_mut(&mut self, id: SwatchId) -> Option<&mut Swatch> {
        self.swatches.iter_mut().find(|swatch| swatch.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn swatch(id: u64, name: &str) -> Swatch {
        Swatch::new(SwatchId(id), name, LinearRgba::new(0.5, 0.25, 0.0, 1.0))
    }

    #[test]
    fn swatches_keep_their_order_and_their_places_when_one_comes_back() {
        let mut swatches = Swatches::default();
        assert!(swatches.insert(usize::MAX, swatch(1, "Brown")));
        assert!(swatches.insert(usize::MAX, swatch(2, "Blue")));
        assert!(swatches.insert(0, swatch(3, "Black")));
        assert!(
            !swatches.insert(1, swatch(2, "Again")),
            "an id is never shared"
        );
        let names = |swatches: &Swatches| -> Vec<String> {
            swatches.iter().map(|swatch| swatch.name.clone()).collect()
        };
        assert_eq!(names(&swatches), ["Black", "Brown", "Blue"]);
        let (position, removed) = swatches.remove(SwatchId(1)).unwrap();
        assert_eq!((position, removed.name.as_str()), (1, "Brown"));
        assert_eq!(swatches.remove(SwatchId(1)), None);
        assert!(swatches.insert(position, removed));
        assert_eq!(names(&swatches), ["Black", "Brown", "Blue"]);
        assert_eq!(swatches.position(SwatchId(2)), Some(2));
    }
}

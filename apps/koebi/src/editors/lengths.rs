//! How editors show and read lengths. The document holds them in millimetres, its units
//! whatever it is set up in; its unit system ([`UnitSystem`]) chooses the unit every field of a
//! length shows them in and reads a bare number typed in: millimetres, inches, points or
//! pixels. A value typed with another unit (`1in` in a field of millimetres) is converted.
//!
//! The Properties editor, a Viewport's header (the stroke's width, the snapping increments) and
//! pages (a custom size), the values typed during a transform and its redo panel all count
//! lengths as the document is set up. A Viewport's rulers do too, and its sidebar with them,
//! unless the person chose the rulers' own unit ([`super::viewport`]).

use koebi_core::expr::{INCH, MILLIMETER, PIXEL, POINT, Unit};
use koebi_doc::{Document, UnitSystem};
use koebi_ui::NumberField;

/// The pixels in an inch of a document's pixels.
const PIXELS_PER_INCH: f64 = 96.0;

/// Nanometres in a millimetre: what a length converted from another unit is rounded to.
const NANOMETRES: f64 = 1.0e6;

/// The unit a document set up in `units` counts its lengths in.
pub(crate) const fn unit_of(units: UnitSystem) -> &'static Unit {
    match units {
        UnitSystem::Metric => &MILLIMETER,
        UnitSystem::Imperial => &INCH,
        UnitSystem::Typographic => &POINT,
        UnitSystem::Pixel => &PIXEL,
    }
}

/// How a field counts lengths: in a unit, with the decimals it needs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Lengths {
    /// Their unit.
    pub(crate) unit: &'static Unit,
    /// Document units (millimetres) in one of that unit.
    pub(crate) per_unit: f64,
    /// Their decimals.
    pub(crate) decimals: usize,
}

impl Lengths {
    /// Lengths in `unit`, to the hundredth of it; a tenth as fine for units of ten millimetres
    /// and more, the inch among them.
    pub(crate) fn of(unit: &'static Unit) -> Self {
        let per_unit = unit.base(PIXELS_PER_INCH) / MILLIMETER.base(PIXELS_PER_INCH);
        Self {
            unit,
            per_unit,
            decimals: if per_unit >= 10.0 { 3 } else { 2 },
        }
    }

    /// Lengths as a document set up in `units` counts them.
    pub(crate) fn system(units: UnitSystem) -> Self {
        Self::of(unit_of(units))
    }

    /// Lengths as `document` counts them, as it is set up.
    pub(crate) fn of_document(document: &Document) -> Self {
        Self::system(document.setup().units)
    }

    /// The length `length`, in document units, counted in this unit.
    pub(crate) fn shown(self, length: f64) -> f64 {
        length / self.per_unit
    }

    /// The length `shown`, counted in this unit, in document units, to the nanometre: a round
    /// number of inches, points or pixels gives the length it names (960 px is 254 mm, not
    /// 253.99999999999994). A length not edited is not stored again: it stays as it was.
    pub(crate) fn stored(self, shown: f64) -> f64 {
        (shown * self.per_unit * NANOMETRES).round() / NANOMETRES
    }

    /// `field`, of a length counted in this unit, with its unit and decimals.
    pub(crate) fn field(self, field: NumberField<'_, f64>) -> NumberField<'_, f64> {
        field.unit(self.unit).decimals(self.decimals)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_unit_system_counts_in_its_unit_and_converts_back_exactly() {
        let expected = [
            (UnitSystem::Metric, "mm", 1.0, 2),
            (UnitSystem::Imperial, "in", 25.4, 3),
            (UnitSystem::Typographic, "pt", 25.4 / 72.0, 2),
            (UnitSystem::Pixel, "px", 25.4 / 96.0, 2),
        ];
        for (units, symbol, per_unit, decimals) in expected {
            let lengths = Lengths::system(units);
            assert_eq!(lengths.unit.symbol, symbol);
            assert!((lengths.per_unit - per_unit).abs() < 1e-12, "{units:?}");
            assert_eq!(lengths.decimals, decimals, "{units:?}");
            let length = 297.0;
            assert!((lengths.stored(lengths.shown(length)) - length).abs() < 1e-9);
        }
        // Round numbers of another unit give round lengths.
        assert_eq!(Lengths::system(UnitSystem::Pixel).stored(960.0), 254.0);
        assert_eq!(Lengths::system(UnitSystem::Typographic).stored(72.0), 25.4);
        let inches = Lengths::system(UnitSystem::Imperial);
        assert_eq!(inches.stored(inches.shown(210.0)), 210.0);
        // An A4 page is 8.27 inches wide, 595 points wide.
        assert!((Lengths::system(UnitSystem::Imperial).shown(210.0) - 8.267_716).abs() < 1e-6);
        assert!((Lengths::system(UnitSystem::Typographic).shown(210.0) - 595.275_6).abs() < 1e-4);
    }
}

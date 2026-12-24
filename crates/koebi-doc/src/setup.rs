//! How a document is set up: the unit system its lengths are shown and typed in, the color
//! mode it is made for, and how it is printed.
//!
//! A document's lengths are always millimetres ([`crate::Quantity::Length`]): the unit system
//! changes how editors show and read them, never what the graph holds. The setup is part of
//! the document, changed by [`crate::Edit::SetSetup`] like the rest, undone and redone with it,
//! and kept in the `META` section of its file (ADR 0031) by the names [`UnitSystem::name`],
//! [`ColorMode::name`] and [`PrintTechnique::name`] give.

/// The units a document's lengths are shown and typed in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum UnitSystem {
    /// Millimetres.
    #[default]
    Metric,
    /// Inches.
    Imperial,
    /// Typographic points, 72 an inch.
    Typographic,
    /// Pixels, 96 an inch.
    Pixel,
}

impl UnitSystem {
    /// Every unit system, in the order a menu lists them.
    pub const ALL: [Self; 4] = [Self::Metric, Self::Imperial, Self::Typographic, Self::Pixel];

    /// Its name in files.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Metric => "metric",
            Self::Imperial => "imperial",
            Self::Typographic => "typographic",
            Self::Pixel => "pixel",
        }
    }

    /// The unit system named `name` in a file.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|units| units.name() == name)
    }
}

/// What a document's colors are made for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ColorMode {
    /// Screens: red, green and blue light.
    #[default]
    Rgb,
    /// Print: cyan, magenta, yellow and black inks, as separations.
    Cmyk,
}

impl ColorMode {
    /// Every color mode, in the order a menu lists them.
    pub const ALL: [Self; 2] = [Self::Rgb, Self::Cmyk];

    /// Its name in files.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Rgb => "rgb",
            Self::Cmyk => "cmyk",
        }
    }

    /// The color mode named `name` in a file.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.name() == name)
    }
}

/// Which inks the press lays: what each color of a printed document is made of. It never
/// changes where a color lies in the stack.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PrintTechnique {
    /// Every color mixed from the four process inks: the cheapest, but thin lines of mixed
    /// colors soften.
    #[default]
    Process,
    /// The process inks, and the colors that name a spot ink laid as their own: sharp lines
    /// where they matter.
    ProcessAndSpot,
    /// Every color as a spot ink: the sharpest and the costliest, without process artwork.
    Spot,
}

impl PrintTechnique {
    /// Every technique, in the order a menu lists them.
    pub const ALL: [Self; 3] = [Self::Process, Self::ProcessAndSpot, Self::Spot];

    /// Its name in files.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Process => "process",
            Self::ProcessAndSpot => "process-and-spot",
            Self::Spot => "spot",
        }
    }

    /// The technique named `name` in a file.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|technique| technique.name() == name)
    }
}

/// How a document is set up: a new one counts in millimetres, for screens, printed in process
/// inks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Setup {
    /// The units its lengths are shown and typed in.
    pub units: UnitSystem,
    /// What its colors are made for.
    pub color_mode: ColorMode,
    /// How it is printed.
    pub print_technique: PrintTechnique,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_choice_reads_back_from_its_name_and_no_two_share_one() {
        for units in UnitSystem::ALL {
            assert_eq!(UnitSystem::from_name(units.name()), Some(units));
        }
        for mode in ColorMode::ALL {
            assert_eq!(ColorMode::from_name(mode.name()), Some(mode));
        }
        for technique in PrintTechnique::ALL {
            assert_eq!(PrintTechnique::from_name(technique.name()), Some(technique));
        }
        assert_eq!(UnitSystem::from_name("cubits"), None);
        assert_eq!(ColorMode::from_name("hexachrome"), None);
        assert_eq!(PrintTechnique::from_name("letterpress"), None);
    }

    #[test]
    fn a_new_document_counts_in_millimetres_for_screens() {
        let setup = Setup::default();
        assert_eq!(setup.units, UnitSystem::Metric);
        assert_eq!(setup.color_mode, ColorMode::Rgb);
        assert_eq!(setup.print_technique, PrintTechnique::Process);
    }
}

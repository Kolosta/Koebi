//! How the document is set up ([`crate::setup`]): its units, color mode and print technique,
//! changed as one step like any other operation.

use super::{Document, Edit, OpError, transaction};
use crate::setup::Setup;

/// Sets how `doc` is set up; nothing when it is set up so already.
///
/// # Errors
///
/// None in practice: a setup always applies. The signature is that of every operation.
pub fn set_setup(doc: &mut Document, setup: Setup) -> Result<(), OpError> {
    if doc.setup() == setup {
        return Ok(());
    }
    transaction(doc, "Document Setup", |doc| {
        doc.apply(Edit::SetSetup(setup))?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::new_document;
    use crate::setup::{PrintTechnique, UnitSystem};

    #[test]
    fn setting_the_setup_is_one_step_and_the_same_setup_none() {
        let (mut doc, _) = new_document().unwrap();
        let steps = doc.undo_labels().count();
        set_setup(&mut doc, Setup::default()).unwrap();
        assert_eq!(doc.undo_labels().count(), steps);
        let points = Setup {
            units: UnitSystem::Typographic,
            print_technique: PrintTechnique::Spot,
            ..Setup::default()
        };
        set_setup(&mut doc, points).unwrap();
        assert_eq!(doc.setup(), points);
        assert_eq!(doc.undo_labels().count(), steps + 1);
        assert!(doc.undo());
        assert_eq!(doc.setup(), Setup::default());
    }
}

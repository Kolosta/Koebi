//! What was copied, to paste anywhere: the session's ([`crate::Session::clipboard`]), shared by
//! every editor and kept when another document opens: the objects Object mode copied last and
//! the marks Line Mark mode did, each for its own mode to paste.

use crate::marks::StrokeMark;
use crate::ops::CopiedObjects;

/// What was copied last, of each kind.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Clipboard {
    marks: Vec<CopiedMark>,
    objects: Option<CopiedObjects>,
}

/// A mark copied, and how far along its line it lay after the first one copied, in the world:
/// what keeps the marks' spacing where they are pasted.
#[derive(Clone, Debug, PartialEq)]
pub struct CopiedMark {
    /// The mark, as it was.
    pub mark: StrokeMark,
    /// How far after the first mark copied of its contour it lay along the line, in document
    /// units.
    pub after: f64,
}

impl Clipboard {
    /// The marks copied, the first where a paste begins and the others as far after it as
    /// they lay; none when no marks were copied.
    pub fn marks(&self) -> &[CopiedMark] {
        &self.marks
    }

    /// Copies `marks`, in place of what was copied, sorted by how far after the first they lie;
    /// a copy of no marks keeps what was copied.
    pub fn copy_marks(&mut self, mut marks: Vec<CopiedMark>) {
        if marks.is_empty() {
            return;
        }
        marks.sort_by(|a, b| a.after.total_cmp(&b.after));
        self.marks = marks;
    }

    /// The objects copied, if any.
    pub const fn objects(&self) -> Option<&CopiedObjects> {
        self.objects.as_ref()
    }

    /// Takes the objects copied out, if any.
    pub(crate) const fn take_objects(&mut self) -> Option<CopiedObjects> {
        self.objects.take()
    }

    /// Copies `objects`, in place of those that were copied.
    pub fn copy_objects(&mut self, objects: CopiedObjects) {
        self.objects = Some(objects);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copied(at: f64, after: f64) -> CopiedMark {
        CopiedMark {
            mark: StrokeMark {
                at,
                ..StrokeMark::default()
            },
            after,
        }
    }

    #[test]
    fn marks_copied_are_kept_by_how_far_after_the_first_until_others_are() {
        let mut clipboard = Clipboard::default();
        assert_eq!(clipboard.marks(), []);
        clipboard.copy_marks(vec![copied(0.6, 12.0), copied(0.2, 0.0)]);
        let after: Vec<f64> = clipboard
            .marks()
            .iter()
            .map(|copied| copied.after)
            .collect();
        assert_eq!(after, [0.0, 12.0]);
        // Copying nothing keeps them; copying others replaces them.
        clipboard.copy_marks(Vec::new());
        assert_eq!(clipboard.marks().len(), 2);
        clipboard.copy_marks(vec![copied(0.9, 0.0)]);
        assert_eq!(clipboard.marks(), [copied(0.9, 0.0)]);
    }
}

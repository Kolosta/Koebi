//! Edits of a mark's objects, by their place in it: in the mark's own list, or in one of those
//! at the ends of a gap's opening.
//!
//! An object without a side of its own reads its mark's, in its own unit; one at a gap's end,
//! the side its gap sits on, at the same distance. Each edit leaves what it does not change
//! drawn where it was.

use super::{MarkObject, MarkShape, MarkSide, StrokeMark, factor};

/// An end of a gap's opening, walking from the line's start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GapEnd {
    /// Where the line stops.
    Start,
    /// Where it goes on.
    End,
}

impl GapEnd {
    /// Its place in [`MarkObject::gap_caps`] and [`MarkObject::gap_objects`].
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }
}

/// A list of objects in a mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ObjectList {
    /// The mark's own.
    Mark,
    /// Those at an end of the gap at this place among the mark's.
    GapEnd(usize, GapEnd),
}

/// The place of an object in a mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ObjectPlace {
    /// The list holding it.
    pub list: ObjectList,
    /// Its place in that list.
    pub index: usize,
}

impl ObjectPlace {
    /// Place `index` of `list`.
    #[must_use]
    pub const fn new(list: ObjectList, index: usize) -> Self {
        Self { list, index }
    }
}

impl StrokeMark {
    /// The objects of `list`; `None` at the ends of an object that is no gap: one that was
    /// keeps the objects of its ends, which draw nothing.
    pub fn list(&self, list: ObjectList) -> Option<&[MarkObject]> {
        match list {
            ObjectList::Mark => Some(&self.objects),
            ObjectList::GapEnd(gap, end) => self
                .objects
                .get(gap)
                .filter(|object| object.shape == MarkShape::Gap)
                .map(|object| object.gap_objects[end.index()].as_slice()),
        }
    }

    /// [`StrokeMark::list`], to change.
    fn list_mut(&mut self, list: ObjectList) -> Option<&mut Vec<MarkObject>> {
        match list {
            ObjectList::Mark => Some(&mut self.objects),
            ObjectList::GapEnd(gap, end) => self
                .objects
                .get_mut(gap)
                .filter(|object| object.shape == MarkShape::Gap)
                .map(|object| &mut object.gap_objects[end.index()]),
        }
    }

    /// The object at `place`, if it has one there.
    pub fn object(&self, place: ObjectPlace) -> Option<&MarkObject> {
        self.list(place.list)?.get(place.index)
    }

    /// [`StrokeMark::object`], to change.
    pub fn object_mut(&mut self, place: ObjectPlace) -> Option<&mut MarkObject> {
        self.list_mut(place.list)?.get_mut(place.index)
    }

    /// The side the object at `place` sits on and its distance from the line, its own or the
    /// one it reads, and whether that distance is a share of the stroke's width.
    fn read_side(&self, place: ObjectPlace) -> Option<(MarkSide, f64, bool)> {
        let object = self.object(place)?;
        let (side, distance, percent) = match (object.side, place.list) {
            (Some((side, distance)), _) => (side, distance, object.percent),
            // Every object of the mark reads its distance in its own unit.
            (None, ObjectList::Mark) => (self.side, self.offset, object.percent),
            (None, ObjectList::GapEnd(gap, _)) => {
                return self.read_side(ObjectPlace::new(ObjectList::Mark, gap));
            }
        };
        Some((side, distance, percent))
    }

    /// The side the object at `place` sits on and its distance from the line, in its own unit
    /// on a stroke `width` wide: its own, or those of its gap, or of its mark.
    pub fn side_of(&self, place: ObjectPlace, width: f64) -> Option<(MarkSide, f64)> {
        let object = self.object(place)?;
        let (side, distance, percent) = self.read_side(place)?;
        let distance = match (percent, object.percent) {
            // As the drawing reads it: nothing on a stroke without width.
            (true, false) => distance * 0.01 * width.abs(),
            (false, true) => distance * factor(true, width),
            _ => distance,
        };
        Some((side, distance))
    }

    /// Gives the object at `place` a side of its own (`own`), the one it read on a stroke
    /// `width` wide, so that it draws where it did; an object with one keeps it. Or takes it
    /// back to its gap's, or its mark's.
    pub fn set_own_side(&mut self, place: ObjectPlace, own: bool, width: f64) {
        let side = self.side_of(place, width).filter(|_| own);
        if let Some(object) = self.object_mut(place) {
            object.side = side;
        }
    }

    /// Puts the object at `place` on `side`, its own then, at the distance it was from the line
    /// on a stroke `width` wide.
    pub fn put_on_side(&mut self, place: ObjectPlace, side: MarkSide, width: f64) {
        let read = self.side_of(place, width);
        if let Some(object) = self.object_mut(place) {
            object.side = read.map(|(_, distance)| (side, distance));
        }
    }

    /// Puts the object at `place` at `distance` from the line, in its own unit, on the side it
    /// was, its own then.
    pub fn put_at_distance(&mut self, place: ObjectPlace, distance: f64) {
        let read = self.read_side(place);
        if let Some(object) = self.object_mut(place) {
            object.side = read.map(|(side, ..)| (side, distance));
        }
    }

    /// Adds an object of `shape` after those of `list`, as Line Mark mode places it
    /// ([`MarkObject::from_shape`]), counted as the mark counts ([`StrokeMark::in_percent`]),
    /// or as its gap does at an end: in lengths, sized on a stroke `width` wide, or one unit
    /// wide without a width. A gap opens nothing at another's end: it is not added there.
    pub fn add_object(&mut self, list: ObjectList, shape: MarkShape, width: f64) {
        let percent = match list {
            ObjectList::Mark => Some(self.in_percent()),
            ObjectList::GapEnd(..) if shape == MarkShape::Gap => None,
            ObjectList::GapEnd(gap, _) => self.objects.get(gap).map(|gap| gap.percent),
        };
        if let (Some(percent), Some(objects)) = (percent, self.list_mut(list)) {
            let width = if width.abs() > 0.0 && width.is_finite() {
                width
            } else {
                1.0
            };
            let mut object = MarkObject::from_shape(shape);
            object.count_in(percent, width);
            objects.push(object);
        }
    }

    /// Removes the object at `place`, if it has one there. Left without objects, the mark
    /// counts in shares ([`StrokeMark::in_percent`]): a distance counted in lengths converts on
    /// a stroke `width` wide, so that the object added next reads the same distance.
    pub fn remove_object(&mut self, place: ObjectPlace, width: f64) {
        let percent = self.in_percent();
        let Some(objects) = self.list_mut(place.list) else {
            return;
        };
        if place.index < objects.len() {
            objects.remove(place.index);
            if self.objects.is_empty() && !percent {
                self.offset *= factor(true, width);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::decorate::tests::{assert_drawn_alike, counted_apart, drawn};
    use super::*;

    /// Place `index` among the mark's own objects.
    const fn own(index: usize) -> ObjectPlace {
        ObjectPlace::new(ObjectList::Mark, index)
    }

    /// The start of the gap [`counted_apart`] holds, in lengths.
    const START: ObjectList = ObjectList::GapEnd(1, GapEnd::Start);

    /// [`counted_apart`] on the left, its gap holding a circle at its start, in shares of the
    /// width, and one at its end, in lengths: both read the gap's distance, in lengths.
    fn with_ends() -> StrokeMark {
        let mut mark = counted_apart(MarkSide::Left);
        let end = |percent: bool, size: f64| MarkObject {
            size,
            percent,
            ..MarkObject::default()
        };
        mark.objects[1].gap_objects = [vec![end(true, 25.0)], vec![end(false, 1.0)]];
        mark
    }

    #[test]
    fn an_object_given_a_side_of_its_own_draws_where_it_did() {
        let mark = counted_apart(MarkSide::Left);
        for index in 0..2 {
            let mut owned = mark.clone();
            owned.set_own_side(own(index), true, 4.0);
            assert_eq!(owned.objects[index].side, Some((MarkSide::Left, 50.0)));
            assert_drawn_alike(drawn(&mark), drawn(&owned));
        }
        // One it has already stays; taken back, it reads the mark's again.
        let mut kept = mark.clone();
        kept.objects[1].side = Some((MarkSide::Right, 3.0));
        kept.set_own_side(own(1), true, 4.0);
        assert_eq!(kept.objects[1].side, Some((MarkSide::Right, 3.0)));
        kept.set_own_side(own(1), false, 4.0);
        assert_eq!(kept, mark);
        // Past the objects, nothing.
        kept.set_own_side(own(2), true, 4.0);
        assert_eq!(kept, mark);
        assert_eq!(kept.side_of(own(2), 4.0), None);
    }

    #[test]
    fn an_object_at_a_gap_s_end_given_a_side_of_its_own_draws_where_it_did() {
        let mark = with_ends();
        // The gap reads 50 units from the line: so do its ends, the start's circle in shares
        // of a width of 4.
        let ends = [
            (GapEnd::Start, Some((MarkSide::Left, 1250.0))),
            (GapEnd::End, Some((MarkSide::Left, 50.0))),
        ];
        for (end, side) in ends {
            let place = ObjectPlace::new(ObjectList::GapEnd(1, end), 0);
            assert_eq!(mark.side_of(place, 4.0), side);
            // Alone there, for what is drawn to tell where it is: centered 50 up the line.
            let mut mark = mark.clone();
            mark.objects.remove(0);
            mark.objects[0].gap_objects[1 - end.index()].clear();
            mark.offset = 50.0;
            let place = ObjectPlace::new(ObjectList::GapEnd(0, end), 0);
            assert!((drawn(&mark).0.center().y + 50.0).abs() < 1e-6);
            let mut owned = mark.clone();
            owned.set_own_side(place, true, 4.0);
            assert_eq!(owned.object(place).unwrap().side, side);
            assert_drawn_alike(drawn(&mark), drawn(&owned));
            owned.set_own_side(place, false, 4.0);
            assert_eq!(owned, mark);
        }
        // On the side its gap has of its own rather than the mark's.
        let mut turned = mark.clone();
        turned.put_on_side(own(1), MarkSide::Right, 4.0);
        turned.put_at_distance(own(1), 6.0);
        let start = ObjectPlace::new(START, 0);
        assert_eq!(turned.side_of(start, 4.0), Some((MarkSide::Right, 150.0)));
        // A gap counting in shares puts its ends on a line without width: at no length.
        let mut flat = mark.clone();
        flat.objects[1].percent = true;
        let end = ObjectPlace::new(ObjectList::GapEnd(1, GapEnd::End), 0);
        assert_eq!(flat.side_of(end, 0.0), Some((MarkSide::Left, 0.0)));
        assert_eq!(flat.side_of(end, 4.0), Some((MarkSide::Left, 2.0)));
    }

    #[test]
    fn a_side_chosen_keeps_the_distance_and_a_distance_the_side() {
        let mark = with_ends();
        let start = ObjectPlace::new(START, 0);
        let mut turned = mark.clone();
        turned.put_on_side(start, MarkSide::Right, 4.0);
        assert_eq!(
            turned.object(start).unwrap().side,
            Some((MarkSide::Right, 1250.0))
        );
        let mut moved = mark.clone();
        moved.put_at_distance(start, 10.0);
        assert_eq!(
            moved.object(start).unwrap().side,
            Some((MarkSide::Left, 10.0))
        );
        moved.put_at_distance(own(0), 20.0);
        assert_eq!(moved.objects[0].side, Some((MarkSide::Left, 20.0)));
        // The rest of the mark stays as it was.
        moved.set_own_side(start, false, 4.0);
        moved.set_own_side(own(0), false, 4.0);
        assert_eq!(moved, mark);
    }

    #[test]
    fn objects_added_count_as_their_mark_and_a_mark_emptied_counts_in_shares() {
        let mut mark = StrokeMark {
            side: MarkSide::Left,
            offset: 2.0,
            objects: vec![MarkObject {
                percent: false,
                size: 1.0,
                ..MarkObject::default()
            }],
            ..StrokeMark::default()
        };
        // In lengths, on a stroke 4 wide: a circle whose radius is the stroke's width.
        mark.add_object(ObjectList::Mark, MarkShape::Circle, 4.0);
        assert_eq!(
            (mark.objects[1].size, mark.objects[1].percent),
            (4.0, false)
        );
        // On a stroke without width, as on one a unit wide.
        mark.add_object(ObjectList::Mark, MarkShape::Circle, 0.0);
        assert_eq!(mark.objects[2].size, 1.0);
        // Emptied, its 2 units from the line are half of the width: a circle added next, in
        // shares, stands there.
        for _ in 0..3 {
            mark.remove_object(own(0), 4.0);
        }
        assert_eq!(mark.objects.len(), 0);
        assert_eq!(mark.offset, 50.0);
        mark.remove_object(own(0), 4.0);
        mark.add_object(ObjectList::Mark, MarkShape::Circle, 4.0);
        assert!(mark.objects[0].percent && mark.in_percent());
    }

    #[test]
    fn objects_at_a_gap_s_end_are_added_and_removed_there_alone() {
        let mark = counted_apart(MarkSide::Left);
        let mut held = mark.clone();
        // Counted as the gap counts, in lengths, though the mark counts in shares.
        held.add_object(START, MarkShape::Diamond, 4.0);
        held.add_object(START, MarkShape::Circle, 4.0);
        let start = &held.objects[1].gap_objects[0];
        assert_eq!(
            start
                .iter()
                .map(|object| (object.shape, object.size, object.percent))
                .collect::<Vec<_>>(),
            [
                (MarkShape::Diamond, 4.0, false),
                (MarkShape::Circle, 4.0, false)
            ]
        );
        assert_eq!(held.objects[1].gap_objects[1].len(), 0);
        held.remove_object(ObjectPlace::new(START, 0), 4.0);
        assert_eq!(held.list(START).unwrap()[0].shape, MarkShape::Circle);
        held.remove_object(ObjectPlace::new(START, 0), 4.0);
        assert_eq!(
            held, mark,
            "the mark's distance stays: it keeps its objects"
        );
        // No gap at a gap's end, and no end to an object that is no gap.
        held.add_object(START, MarkShape::Gap, 4.0);
        let rectangle = ObjectList::GapEnd(0, GapEnd::End);
        held.add_object(rectangle, MarkShape::Circle, 4.0);
        held.remove_object(ObjectPlace::new(rectangle, 0), 4.0);
        assert_eq!(held, mark);
        assert_eq!(held.list(rectangle), None);
    }
}

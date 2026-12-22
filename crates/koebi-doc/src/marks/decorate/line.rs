//! One subpath's placement: where each object goes along the line and across it, its
//! outline there, and the gaps that open the line and cut the objects they meet.

use koebi_core::LinearRgba;
use koebi_geom::{
    Affine, Align, BooleanOp, Cap, Contour, Contours, Dashes, FillRule, Join, Point, Rect,
    StrokeOffset, StrokeStyle, Vector,
};

use super::{Decorations, across, frame, rigid, toward_left};
use crate::instanced::StampMode;
use crate::marks::{GapCap, MarkBend, MarkObject, MarkShape, MarkSide, units};

/// Where an object goes on its line.
#[derive(Clone, Copy, Debug)]
pub(super) struct Place {
    /// How far along it.
    pub(super) at: f64,
    pub(super) side: MarkSide,
    /// How far across it, toward that side.
    pub(super) offset: f64,
    /// What the gap opens when the object stands at one of its ends.
    pub(super) end_of: Option<Stretch>,
}

impl Place {
    /// How far across the line its object stands: none on it.
    fn across(self) -> f64 {
        match self.side {
            MarkSide::Center => 0.0,
            _ => self.offset,
        }
    }
}

/// A stretch of a line, between two arc lengths.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Stretch {
    from: f64,
    to: f64,
}

impl Stretch {
    /// Its first half and its second.
    fn halves(self) -> [Self; 2] {
        let middle = f64::midpoint(self.from, self.to);
        [(self.from, middle), (middle, self.to)].map(|(from, to)| Self { from, to })
    }
}

/// A gap that cuts the objects of its line.
#[derive(Debug)]
pub(super) struct Cut {
    stretch: Stretch,
    /// What it opens of the line.
    opening: Contours,
    /// How far its caps may reach past the stretch.
    cap: f64,
}

/// Everything placing objects on one subpath takes.
pub(super) struct Line<'a> {
    pub(super) contour: &'a Contour,
    pub(super) length: f64,
    pub(super) width: f64,
    pub(super) stroke_color: LinearRgba,
    pub(super) tolerance: f64,
    /// The gaps that cut its objects.
    pub(super) cuts: Vec<Cut>,
}

impl Line<'_> {
    /// A length in units: `value` as is, or a share of the stroke's width in percent.
    pub(super) fn units(&self, value: f64, percent: bool) -> f64 {
        units(value, percent, self.width)
    }

    /// The outline of `object` at `place`.
    fn outline(&self, object: &MarkObject, place: Place) -> Option<Contours> {
        let Place { at, side, .. } = place;
        let offset = place.across();
        let size = self.units(object.size, object.percent);
        let width = self.units(object.width, object.percent);
        let (frame, bend) = frame(self.contour, at)?;
        let toward = across(side, frame, self.contour, bend);
        if object.wraps() {
            // The band of the line's stretch the rectangle spans, moved across by the offset.
            let stretch = self.contour.between(at - size, at + size);
            let signed = if toward.dot(frame.right) > 0.0 {
                offset
            } else {
                -offset
            };
            let style = StrokeStyle {
                width: 2.0 * width,
                align: if signed >= 0.0 {
                    Align::Right
                } else {
                    Align::Left
                },
                offset: StrokeOffset::Units(signed.abs()),
                cap: Cap::Butt { tilt: 0.0 },
                join: Join::Round,
                dashes: Dashes::default(),
            };
            let mut wrapped = Contours::default();
            wrapped.push(stretch);
            return Some(koebi_geom::outline(&wrapped, &style, self.tolerance));
        }
        let shape = rigid(object.shape, size, width)?;
        // Chord: the shape spans straight between the line's points at its two ends.
        let (center, direction) = if object.bend == MarkBend::Chord {
            let ends = (
                frame_point(self.contour, at - size),
                frame_point(self.contour, at + size),
            );
            match ends {
                (Some(a), Some(b)) => {
                    (a.midpoint(b), (b - a).normalized().unwrap_or(frame.tangent))
                }
                _ => (frame.point, frame.tangent),
            }
        } else {
            (frame.point, frame.tangent)
        };
        // The shape's y goes toward its side: mirrored when that is the left.
        let mirrored = toward_left(toward, frame);
        let normal = if mirrored {
            Vector::new(direction.y, -direction.x)
        } else {
            Vector::new(-direction.y, direction.x)
        };
        let place = Affine::new([
            direction.x,
            direction.y,
            normal.x,
            normal.y,
            center.x + toward.x * offset,
            center.y + toward.y * offset,
        ]) * Affine::rotate(object.rotation);
        let placed = shape.transformed(place);
        if !mirrored {
            return Some(placed);
        }
        // A mirror turns its outline round: every outline winds the same way, for those that
        // overlap to make one region.
        let mut outline = Contours::default();
        for contour in placed.contours() {
            outline.push(contour.reversed());
        }
        Some(outline)
    }

    /// Where `object` of a point at `place` goes: shifted along by its own distance, on its own
    /// side when it has one.
    fn read(&self, object: &MarkObject, place: Place) -> Place {
        let (side, offset) = object
            .side
            .map_or((place.side, place.offset), |(side, offset)| {
                (side, self.units(offset, object.percent))
            });
        Place {
            at: place.at + self.units(object.along, object.percent),
            side,
            offset,
            ..place
        }
    }

    /// Adds `object` of a point at `place` to `decorations`.
    pub(super) fn add(&self, object: &MarkObject, place: Place, decorations: &mut Decorations) {
        let place = self.read(object, place);
        if object.shape == MarkShape::Gap {
            self.gap(object, place, decorations);
            return;
        }
        let Some(outline) = self.outline(object, place) else {
            return;
        };
        if object.mode == StampMode::Subtract {
            decorations.cut.push((outline, object.opacity));
            return;
        }
        let outline = self.cut(outline, object, place);
        if outline.is_empty() {
            return;
        }
        if object.mode == StampMode::Fusion {
            decorations.fused.append(outline);
            return;
        }
        let color = if object.stroke_color {
            self.stroke_color
        } else {
            object.color
        };
        decorations
            .drawn
            .push((outline, color, object.opacity, object.blend, object.front));
    }

    /// Opens the line over `object.size` centered on `place`, with its caps, and adds the
    /// objects at its two ends.
    fn gap(&self, object: &MarkObject, place: Place, decorations: &mut Decorations) {
        let stretch = self.stretch(object, place);
        if stretch.to > stretch.from && object.opacity > 0.0 {
            let opening = self.opening(object, stretch, place.offset);
            if object.opacity >= 1.0 {
                decorations.opened.append(opening);
            } else {
                decorations.faded.push((opening, object.opacity));
            }
        }
        for (at, objects) in [stretch.from, stretch.to]
            .into_iter()
            .zip(&object.gap_objects)
        {
            let end = Place {
                at,
                end_of: Some(stretch),
                ..place
            };
            for marker in objects {
                if marker.shape != MarkShape::Gap {
                    self.add(marker, end, decorations);
                }
            }
        }
    }

    /// What a gap `object` at `place` opens.
    fn stretch(&self, object: &MarkObject, place: Place) -> Stretch {
        let half = self.units(object.size, object.percent).abs() * 0.5;
        Stretch {
            from: place.at - half,
            to: place.at + half,
        }
    }

    /// The opening of a gap `object` over `stretch`, its objects `offset` across: wider than the
    /// stroke, each end of its cap.
    fn opening(&self, object: &MarkObject, stretch: Stretch, offset: f64) -> Contours {
        let half = self.width + offset.abs();
        let [start, end] = object.gap_caps;
        if start == end {
            return self.band(stretch, half, start);
        }
        // Two caps: each half of the opening with its own.
        let [first, second] = stretch.halves();
        let mut opening = self.band(first, half, start);
        opening.append(self.band(second, half, end));
        opening
    }

    /// The line's `stretch` outlined `half` a width either way, its ends of `cap`.
    fn band(&self, stretch: Stretch, half: f64, cap: GapCap) -> Contours {
        let mut line = Contours::default();
        line.push(self.contour.between(stretch.from, stretch.to));
        let style = StrokeStyle {
            width: 2.0 * half,
            cap: match cap {
                GapCap::Butt => Cap::Butt { tilt: 0.0 },
                GapCap::Round => Cap::Round,
                GapCap::Square => Cap::Square,
            },
            join: Join::Round,
            ..StrokeStyle::default()
        };
        koebi_geom::outline(&line, &style, self.tolerance)
    }

    /// What a gap `object` of a point at `place` cuts of the objects of the line; `None` when it
    /// is no gap or cuts none.
    pub(super) fn cutting(&self, object: &MarkObject, place: Place) -> Option<Cut> {
        let cuts = object.shape == MarkShape::Gap && object.gap_cuts_objects;
        if !cuts || object.opacity < 1.0 {
            return None;
        }
        let place = self.read(object, place);
        let stretch = self.stretch(object, place);
        (stretch.to > stretch.from).then(|| Cut {
            stretch,
            opening: self.opening(object, stretch, place.offset),
            cap: self.width + place.offset.abs(),
        })
    }

    /// How far `object`, outlined as `outline` at `place`, reaches along the line and across it.
    fn reach(&self, outline: &Contours, object: &MarkObject, place: Place) -> Option<[f64; 2]> {
        if object.wraps() {
            let [size, width] =
                [object.size, object.width].map(|value| self.units(value, object.percent).abs());
            return Some([size, width + place.across().abs() + self.tolerance]);
        }
        // Rigid, whichever way it turns: to the farthest corner of its bounds.
        let point = frame_point(self.contour, place.at)?;
        let Rect { min, max } = outline.bounds();
        let farthest = |at: f64, from: f64, to: f64| (at - from).abs().max((to - at).abs());
        let reach = farthest(point.x, min.x, max.x).hypot(farthest(point.y, min.y, max.y));
        Some([reach; 2])
    }

    /// `outline`, of `object` at `place`, cut by the gaps that do and lie about it on the line,
    /// but the one at whose end it stands: as each opens the line, and straight across as far as
    /// the object reaches, for nothing of it to stay over the gap. What is near off the line, on
    /// the other side of a bend, is left alone.
    fn cut(&self, outline: Contours, object: &MarkObject, place: Place) -> Contours {
        if self.cuts.is_empty() {
            return outline;
        }
        let Some([along, across]) = self.reach(&outline, object, place) else {
            return outline;
        };
        let mut openings = Contours::default();
        for cut in &self.cuts {
            if place.end_of != Some(cut.stretch)
                && self.distance(place.at, cut.stretch) <= along + cut.cap
            {
                openings.append(cut.opening.clone());
                openings.append(self.band(cut.stretch, across, GapCap::Butt));
            }
        }
        if openings.is_empty() {
            return outline;
        }
        let rule = FillRule::NonZero;
        koebi_geom::boolean(&outline, rule, &openings, rule, BooleanOp::Subtract)
    }

    /// How far along the line an object at `at` is from `stretch`, the shorter way round a
    /// closed one; none on it.
    fn distance(&self, at: f64, stretch: Stretch) -> f64 {
        let middle = f64::midpoint(stretch.from, stretch.to);
        let away = if self.contour.is_closed() {
            let round = (at - middle).rem_euclid(self.length);
            round.min(self.length - round)
        } else {
            // Past an end, it stands at that end.
            (at.max(0.0).min(self.length) - middle).abs()
        };
        (away - 0.5 * (stretch.to - stretch.from)).max(0.0)
    }
}

/// The point of `contour` at arc length `at`, round it when it is closed.
fn frame_point(contour: &Contour, at: f64) -> Option<Point> {
    contour.point_at_length(at).map(|(point, _)| point)
}

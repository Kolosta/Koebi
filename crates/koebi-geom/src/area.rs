//! The area contours enclose: [`Contour::signed_area`], by Green's theorem over their segments,
//! and [`Contours::area`], of the region a fill rule covers.

use crate::contour::{Contour, Contours, FillRule};
use crate::{Affine, Segment, simplify, solve};

impl Contour {
    /// The area it goes round, closed by a line if it is open: positive one way round, negative
    /// the other, counted as many times as it goes round it. Exact but for rational segments,
    /// within a billionth of their size squared.
    #[must_use]
    pub fn signed_area(&self) -> f64 {
        let Some(first) = self.segments().first() else {
            return 0.0;
        };
        // Brought to its start before anything is computed: what lies far from the origin keeps
        // its precision, and the line closing an open contour, which ends there, sweeps nothing.
        let home = Affine::translate(-first.start().to_vector());
        (self.segments().iter())
            .map(|segment| swept(&segment.transformed(home)))
            .sum()
    }
}

/// The area `segment` sweeps, seen from the origin.
fn swept(segment: &Segment) -> f64 {
    if let Segment::Line([start, end]) = segment {
        return 0.5 * start.to_vector().cross(end.to_vector());
    }
    let accuracy = segment.hull_length().powi(2) * 1e-9;
    solve::integrate(
        &|t| 0.5 * segment.eval(t).to_vector().cross(segment.derivative(t)),
        0.0,
        1.0,
        accuracy,
    )
}

impl Contours {
    /// The area of the region they fill under `rule`, open ones closed by a line: what they
    /// cover twice counts once.
    #[must_use]
    pub fn area(&self, rule: FillRule) -> f64 {
        let region = simplify(self, rule);
        (region.contours().iter())
            .map(Contour::signed_area)
            .sum::<f64>()
            .abs()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Path, Point, Rect, Vector};
    use core::f64::consts::PI;

    fn square(from: f64, to: f64) -> Contours {
        Path::rectangle(Rect::new(Point::new(from, from), Point::new(to, to))).contours()
    }

    #[test]
    fn an_exact_ellipse_s_area_is_pi_a_b_wherever_it_lies() {
        for center in [Point::ORIGIN, Point::new(1e6, -3e6)] {
            let ellipse = Path::exact_ellipse(center, Vector::new(3.0, 2.0)).contours();
            let area = ellipse.area(FillRule::NonZero);
            assert!((area - 6.0 * PI).abs() < 1e-6, "{area}");
        }
    }

    #[test]
    fn a_small_curve_far_from_the_origin_is_measured_at_once() {
        // Its points keep seven digits of its size there: measured from the origin, the noise
        // of the others would be integrated for a minute.
        let radii = Vector::new(0.003, 0.003);
        let ellipse = Path::exact_ellipse(Point::new(1e6, -3e6), radii).contours();
        let started = std::time::Instant::now();
        let area = ellipse.contours()[0].signed_area().abs();
        assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());
        assert!((area / (0.003 * 0.003 * PI) - 1.0).abs() < 1e-6, "{area}");
    }

    #[test]
    fn the_way_round_gives_the_sign_and_an_open_contour_is_closed() {
        let contour = square(0.0, 4.0).contours()[0].clone();
        let area = contour.signed_area();
        assert_eq!(area.abs(), 16.0);
        assert_eq!(contour.reversed().signed_area(), -area);
        // Its last side left out, the line closing it stands for it.
        let open = Contour::new(contour.segments()[..3].to_vec(), false);
        assert_eq!(open.signed_area(), area);
        assert_eq!(Contour::new(Vec::new(), true).signed_area(), 0.0);
    }

    #[test]
    fn a_region_counts_what_its_rule_fills_once() {
        let mut both = square(0.0, 10.0);
        both.append(square(4.0, 6.0));
        assert!((both.area(FillRule::NonZero) - 100.0).abs() < 1e-9);
        assert!((both.area(FillRule::EvenOdd) - 96.0).abs() < 1e-9);
        assert_eq!(Contours::default().area(FillRule::NonZero), 0.0);
    }
}

//! Mix nodes (ADR 0039): A going to B by a Factor, one kind per type of A and B ([`FAMILY`]):
//! numbers, vectors, and colors in linear light by a blend mode ([`colors`]). The graph alone
//! decides it: evaluation and what an editor shows of an input it drives read it alike
//! ([`numbers`], [`vectors`], [`colors`]). Muted, they give their A.
//!
//! The Factor is kept between 0 and 1 unless *Clamp factor* is off, and then goes past A and B.
//! A result that is no finite number gives 0.

use super::*;
use crate::value::SocketType;

/// The Mix kinds, numbers first.
pub const FAMILY: &KindFamily = &KindFamily {
    name: "Mix",
    kinds: &[
        (SocketType::Float, float::KIND),
        (SocketType::Vector, vector::KIND),
        (SocketType::Color, color::KIND),
    ],
};

/// What output `output` of a Mix node of `kind` gives, `read` giving the value each input
/// takes, each 0 when it gives none. `None` for another kind, or an output it does not have.
pub(crate) fn computed(
    kind: &NodeKind,
    output: usize,
    mut read: impl FnMut(usize) -> Option<Value>,
) -> Option<Value> {
    // Every kind's only output is its result.
    if output != 0 {
        return None;
    }
    let mut get = |index: usize| read(index).unwrap_or(Value::None);
    let number = |value: Value| f64::from_value(&value).unwrap_or(0.0);
    let flag = |value: Value| bool::from_value(&value).unwrap_or(false);
    let factor = |factor: f64, clamp: bool| {
        if clamp {
            factor.clamp(0.0, 1.0)
        } else {
            factor
        }
    };
    if kind.id == float::KIND.id {
        let f = factor(
            number(get(float::FACTOR.index())),
            flag(get(float::CLAMP_FACTOR.index())),
        );
        let (a, b) = (number(get(float::A.index())), number(get(float::B.index())));
        Some(Value::Float(numbers(f, a, b)))
    } else if kind.id == vector::KIND.id {
        let f = factor(
            number(get(vector::FACTOR.index())),
            flag(get(vector::CLAMP_FACTOR.index())),
        );
        let point = |value: Value| Vector::from_value(&value).unwrap_or(Vector::ZERO);
        let (a, b) = (point(get(vector::A.index())), point(get(vector::B.index())));
        Some(Value::Vector(vectors(f, a, b)))
    } else if kind.id == color::KIND.id {
        let mode = BlendMode::from_value(&get(color::BLEND_MODE.index())).unwrap_or_default();
        let f = factor(
            number(get(color::FACTOR.index())),
            flag(get(color::CLAMP_FACTOR.index())),
        );
        let paint = |value: Value| LinearRgba::from_value(&value).unwrap_or_default();
        let (a, b) = (paint(get(color::A.index())), paint(get(color::B.index())));
        let clamp = flag(get(color::CLAMP_RESULT.index()));
        Some(Value::Color(colors(mode, f, (a, b), clamp)))
    } else {
        None
    }
}

/// `a` going to `b` by `factor`: exactly `a` at 0 and `b` at 1, however far apart; 0 for a
/// result that is no finite number.
#[must_use]
pub fn numbers(factor: f64, a: f64, b: f64) -> f64 {
    let result = a * (1.0 - factor) + b * factor;
    if result.is_finite() { result } else { 0.0 }
}

/// `a` going to `b` by `factor`, each component as [`numbers`].
#[must_use]
pub fn vectors(factor: f64, a: Vector, b: Vector) -> Vector {
    Vector::new(numbers(factor, a.x, b.x), numbers(factor, a.y, b.y))
}

/// `a` going by `factor` to what `b` makes of it in blend mode `mode`, in linear light: `b`
/// itself in Normal, so that a color can fade to a transparent one, and otherwise `b`
/// composited onto `a` in the mode, as a layer onto the one below ([`BlendMode::composite`]).
/// Mixed with their opacities (premultiplied), so that a transparent color lends none of its
/// own; the color kept between 0 and 1 when `clamp`, the opacity always, once the color is
/// taken back from the opacity it was mixed with.
#[must_use]
pub fn colors(
    mode: BlendMode,
    factor: f64,
    (a, b): (LinearRgba, LinearRgba),
    clamp: bool,
) -> LinearRgba {
    let premultiplied = |c: LinearRgba| [c.r * c.a, c.g * c.a, c.b * c.a, c.a];
    let (from, source) = (premultiplied(a), premultiplied(b));
    let to = if mode == BlendMode::Normal {
        source
    } else {
        mode.composite(from, source)
    };
    let mixed = [0, 1, 2, 3]
        .map(|channel| numbers(factor, f64::from(from[channel]), f64::from(to[channel])));
    let channel = |premultiplied: f64| {
        let straight = if mixed[3] > 0.0 {
            premultiplied / mixed[3]
        } else {
            0.0
        };
        let straight = if clamp {
            straight.clamp(0.0, 1.0)
        } else {
            straight
        };
        narrow(if straight.is_finite() { straight } else { 0.0 })
    };
    LinearRgba::new(
        channel(mixed[0]),
        channel(mixed[1]),
        channel(mixed[2]),
        narrow(mixed[3].clamp(0.0, 1.0)),
    )
}

/// `value`, a channel of a color, as colors hold it.
#[allow(
    clippy::cast_possible_truncation,
    reason = "a color's channel, which an f32 holds to well past what a display shows"
)]
const fn narrow(value: f64) -> f32 {
    value as f32
}

/// A Mix node of numbers.
pub mod float {
    use super::*;
    kind!(MixFloat);
    /// How far it goes from A to B.
    pub const FACTOR: In<MixFloat, f64> = In::new(0);
    /// What it gives at 0.
    pub const A: In<MixFloat, f64> = In::new(1);
    /// What it gives at 1.
    pub const B: In<MixFloat, f64> = In::new(2);
    /// Whether the Factor is kept between 0 and 1.
    pub const CLAMP_FACTOR: In<MixFloat, bool> = In::new(3);
    /// A gone to B by the Factor.
    pub const RESULT: Out<MixFloat, f64> = Out::new(0);
    /// Its definition.
    pub const KIND: &NodeKind = &NodeKind {
        id: "koebi.math.mix.float",
        name: "Mix",
        family: Family::Math,
        inputs: &[
            FACTOR
                .decl("Factor")
                .quantity(Quantity::Percent)
                .initial(Initial::Float(0.5)),
            A.decl("A").initial(Initial::Float(0.0)),
            B.decl("B").initial(Initial::Float(1.0)),
            CLAMP_FACTOR
                .decl("Clamp factor")
                .initial(Initial::Bool(true)),
        ],
        outputs: &[RESULT.decl("Result").muted(A.index())],
    };
}

/// A Mix node of vectors.
pub mod vector {
    use super::*;
    kind!(MixVector);
    /// How far it goes from A to B.
    pub const FACTOR: In<MixVector, f64> = In::new(0);
    /// What it gives at 0.
    pub const A: In<MixVector, Vector> = In::new(1);
    /// What it gives at 1.
    pub const B: In<MixVector, Vector> = In::new(2);
    /// Whether the Factor is kept between 0 and 1.
    pub const CLAMP_FACTOR: In<MixVector, bool> = In::new(3);
    /// A gone to B by the Factor.
    pub const RESULT: Out<MixVector, Vector> = Out::new(0);
    /// Its definition.
    pub const KIND: &NodeKind = &NodeKind {
        id: "koebi.math.mix.vector",
        name: "Mix",
        family: Family::Math,
        inputs: &[
            FACTOR
                .decl("Factor")
                .quantity(Quantity::Percent)
                .initial(Initial::Float(0.5)),
            A.decl("A").initial(Initial::Vector(0.0, 0.0)),
            B.decl("B").initial(Initial::Vector(1.0, 1.0)),
            CLAMP_FACTOR
                .decl("Clamp factor")
                .initial(Initial::Bool(true)),
        ],
        outputs: &[RESULT.decl("Result").muted(A.index())],
    };
}

/// A Mix node of colors.
pub mod color {
    use super::*;
    kind!(MixColor);
    /// How B makes A over: Normal, or as a layer in that mode.
    pub const BLEND_MODE: In<MixColor, BlendMode> = In::new(0);
    /// How far it goes from A to what B makes of it.
    pub const FACTOR: In<MixColor, f64> = In::new(1);
    /// What it gives at 0.
    pub const A: In<MixColor, LinearRgba> = In::new(2);
    /// What makes A over at 1.
    pub const B: In<MixColor, LinearRgba> = In::new(3);
    /// Whether the Factor is kept between 0 and 1.
    pub const CLAMP_FACTOR: In<MixColor, bool> = In::new(4);
    /// Whether the color it gives is kept between 0 and 1, in linear light.
    pub const CLAMP_RESULT: In<MixColor, bool> = In::new(5);
    /// A gone by the Factor to what B makes of it.
    pub const RESULT: Out<MixColor, LinearRgba> = Out::new(0);
    /// Its definition.
    pub const KIND: &NodeKind = &NodeKind {
        id: "koebi.math.mix.color",
        name: "Mix",
        family: Family::Math,
        inputs: &[
            BLEND_MODE
                .decl("Blend mode")
                .initial(Initial::Enum(EnumKind::BlendMode, 0)),
            FACTOR
                .decl("Factor")
                .quantity(Quantity::Percent)
                .initial(Initial::Float(0.5)),
            A.decl("A").initial(BLACK),
            B.decl("B").initial(WHITE),
            CLAMP_FACTOR
                .decl("Clamp factor")
                .initial(Initial::Bool(true)),
            CLAMP_RESULT
                .decl("Clamp result")
                .initial(Initial::Bool(false)),
        ],
        outputs: &[RESULT.decl("Result").muted(A.index())],
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: LinearRgba = LinearRgba::new(1.0, 0.0, 0.0, 1.0);
    const GRAY: LinearRgba = LinearRgba::new(0.5, 0.5, 0.5, 1.0);
    const CLEAR: LinearRgba = LinearRgba::new(0.0, 0.0, 1.0, 0.0);

    fn near(a: LinearRgba, b: LinearRgba) -> bool {
        [a.r - b.r, a.g - b.g, a.b - b.b, a.a - b.a]
            .iter()
            .all(|d| d.abs() < 1e-6)
    }

    #[test]
    fn numbers_and_vectors_go_from_a_to_b() {
        assert_eq!(numbers(0.25, 2.0, 6.0), 3.0);
        assert_eq!(numbers(1.5, 0.0, 2.0), 3.0);
        assert_eq!(numbers(0.5, f64::MAX, -f64::MAX), 0.0);
        // Exact at both ends, and no overflow between ends far apart.
        assert_eq!(numbers(1.0, 1e16, 1.0), 1.0);
        assert_eq!(numbers(0.0, 1.0, 1e16), 1.0);
        let half = numbers(0.25, f64::MAX, -f64::MAX) / (f64::MAX / 2.0);
        assert!((half - 1.0).abs() < 1e-12, "{half}");
        assert_eq!(numbers(1.0, 0.0, f64::INFINITY), 0.0);
        let v = vectors(0.5, Vector::new(0.0, 2.0), Vector::new(2.0, 4.0));
        assert_eq!(v, Vector::new(1.0, 3.0));
    }

    #[test]
    fn normal_fades_to_a_transparent_color_without_taking_its_hue() {
        assert!(near(
            colors(BlendMode::Normal, 0.5, (RED, GRAY), false),
            LinearRgba::new(0.75, 0.25, 0.25, 1.0)
        ));
        // Halfway to a transparent blue: red, half as opaque.
        let faded = colors(BlendMode::Normal, 0.5, (RED, CLEAR), false);
        assert!(near(faded, LinearRgba::new(1.0, 0.0, 0.0, 0.5)));
        assert!(near(
            colors(BlendMode::Normal, 1.0, (RED, CLEAR), false),
            LinearRgba::new(0.0, 0.0, 0.0, 0.0)
        ));
    }

    #[test]
    fn blend_modes_mix_to_b_composited_onto_a() {
        // Multiplying red by gray halves it; a transparent B changes nothing.
        let multiplied = colors(BlendMode::Multiply, 1.0, (RED, GRAY), false);
        assert!(near(multiplied, LinearRgba::new(0.5, 0.0, 0.0, 1.0)));
        assert!(near(
            colors(BlendMode::Multiply, 1.0, (RED, CLEAR), false),
            RED
        ));
        let halfway = colors(BlendMode::Multiply, 0.5, (RED, GRAY), false);
        assert!(near(halfway, LinearRgba::new(0.75, 0.0, 0.0, 1.0)));
        // Erase takes away what B covers.
        let erased = colors(
            BlendMode::Erase,
            1.0,
            (RED, LinearRgba::new(0.0, 0.0, 0.0, 0.25)),
            false,
        );
        assert!(near(erased, LinearRgba::new(1.0, 0.0, 0.0, 0.75)));
    }

    #[test]
    fn past_its_ends_the_color_is_clamped_when_asked_and_the_opacity_always() {
        let past = colors(BlendMode::Normal, 2.0, (GRAY, RED), false);
        assert!(past.r > 1.0 && past.g < 0.0);
        let clamped = colors(BlendMode::Normal, 2.0, (GRAY, RED), true);
        assert!(near(clamped, LinearRgba::new(1.0, 0.0, 0.0, 1.0)));
        let faded = colors(BlendMode::Normal, 2.0, (RED, CLEAR), false);
        assert_eq!(faded.a, 0.0);
    }

    #[test]
    fn one_color_of_two_opacities_mixed_past_its_ends_stays_that_color() {
        let half = LinearRgba::new(1.0, 0.0, 0.0, 0.5);
        for factor in [-0.5, 1.5, 2.0, 3.0] {
            let mixed = colors(BlendMode::Normal, factor, (half, RED), false);
            assert!(
                near(mixed, LinearRgba::new(1.0, 0.0, 0.0, mixed.a)),
                "{factor}: {mixed:?}"
            );
        }
        assert_eq!(colors(BlendMode::Normal, 2.0, (half, RED), false).a, 1.0);
    }

    #[test]
    fn each_kind_computes_its_result_from_its_initial_values() {
        for &(_, kind) in FAMILY.kinds {
            let read = |index: usize| kind.inputs.get(index).map(|input| input.initial.value());
            assert!(computed(kind, 0, read).is_some(), "{}", kind.id);
            assert_eq!(computed(kind, 1, |_| None), None);
            // Muted, A.
            assert_eq!(
                kind.muted_input(0),
                kind.inputs.iter().position(|input| input.name == "A")
            );
        }
        let read = |index: usize| {
            float::KIND
                .inputs
                .get(index)
                .map(|input| input.initial.value())
        };
        assert_eq!(computed(float::KIND, 0, read), Some(Value::Float(0.5)));
    }
}

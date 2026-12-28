//! Random Value nodes (ADR 0039): a value drawn at random from its Seed, one kind per type
//! ([`FAMILY`]): a number or a vector between Min and Max, a whole number from Min to Max, a
//! boolean true as often as its Probability says. The same Seed gives the same value, on every
//! platform: [`koebi_geom::Rng`] draws it, with whole-number arithmetic alone. The graph alone
//! decides it: evaluation and what an editor shows of an input it drives read it alike
//! ([`numbers`], [`whole_numbers`], [`vectors`], [`booleans`]). Muted, they give their Min, and
//! a boolean nothing.

use koebi_geom::Rng;

use super::*;
use crate::value::SocketType;

/// The Random Value kinds, numbers first.
pub const FAMILY: &KindFamily = &KindFamily {
    name: "Random Value",
    kinds: &[
        (SocketType::Float, float::KIND),
        (SocketType::Int, int::KIND),
        (SocketType::Vector, vector::KIND),
        (SocketType::Bool, boolean::KIND),
    ],
};

/// What output `output` of a Random Value node of `kind` gives, `read` giving the value each
/// input takes, each 0 when it gives none. `None` for another kind, or an output it does not
/// have.
pub(crate) fn computed(
    kind: &NodeKind,
    output: usize,
    mut read: impl FnMut(usize) -> Option<Value>,
) -> Option<Value> {
    // Every kind's only output is its value.
    if output != 0 {
        return None;
    }
    let mut get = |index: usize| read(index).unwrap_or(Value::None);
    let number = |value: Value| f64::from_value(&value).unwrap_or(0.0);
    let whole = |value: Value| i64::from_value(&value).unwrap_or(0);
    if kind.id == float::KIND.id {
        let (min, max) = (
            number(get(float::MIN.index())),
            number(get(float::MAX.index())),
        );
        let seed = whole(get(float::SEED.index()));
        Some(Value::Float(numbers(seed, min, max)))
    } else if kind.id == int::KIND.id {
        let (min, max) = (whole(get(int::MIN.index())), whole(get(int::MAX.index())));
        let seed = whole(get(int::SEED.index()));
        Some(Value::Int(whole_numbers(seed, min, max)))
    } else if kind.id == vector::KIND.id {
        let point = |value: Value| Vector::from_value(&value).unwrap_or(Vector::ZERO);
        let (min, max) = (
            point(get(vector::MIN.index())),
            point(get(vector::MAX.index())),
        );
        let seed = whole(get(vector::SEED.index()));
        Some(Value::Vector(vectors(seed, min, max)))
    } else if kind.id == boolean::KIND.id {
        let probability = number(get(boolean::PROBABILITY.index()));
        let seed = whole(get(boolean::SEED.index()));
        Some(Value::Bool(booleans(seed, probability)))
    } else {
        None
    }
}

/// The generator of `seed`.
const fn generator(seed: i64) -> Rng {
    Rng::new(seed.cast_unsigned())
}

/// A number drawn from `seed` between `min` and `max`, `min` included; 0 for one that is no
/// finite number.
#[must_use]
pub fn numbers(seed: i64, min: f64, max: f64) -> f64 {
    mix::numbers(generator(seed).unit(), min, max)
}

/// A whole number drawn from `seed` from `min` to `max`, both included, each as likely: from
/// the smaller to the larger, whichever comes first.
#[must_use]
pub fn whole_numbers(seed: i64, min: i64, max: i64) -> i64 {
    let (low, high) = (min.min(max), min.max(max));
    // How many there are, 2^64 at most, and which of them by the high bits of a product.
    let count = (i128::from(high) - i128::from(low) + 1).cast_unsigned();
    let drawn = (u128::from(generator(seed).next_u64()) * count) >> 64;
    let drawn = i128::from(low) + drawn.cast_signed();
    i64::try_from(drawn).unwrap_or(low)
}

/// A vector drawn from `seed` between `min` and `max`, each component as [`numbers`] draws it,
/// X first.
#[must_use]
pub fn vectors(seed: i64, min: Vector, max: Vector) -> Vector {
    let mut rng = generator(seed);
    let x = mix::numbers(rng.unit(), min.x, max.x);
    Vector::new(x, mix::numbers(rng.unit(), min.y, max.y))
}

/// A boolean drawn from `seed`, true as often as `probability` says: never at 0 or below,
/// always at 1 or above.
#[must_use]
pub fn booleans(seed: i64, probability: f64) -> bool {
    generator(seed).unit() < probability
}

/// A Random Value node of numbers.
pub mod float {
    use super::*;
    kind!(RandomFloat);
    /// The least it gives.
    pub const MIN: In<RandomFloat, f64> = In::new(0);
    /// The most it gives, which it reaches only by rounding.
    pub const MAX: In<RandomFloat, f64> = In::new(1);
    /// What it draws from: another seed, another value.
    pub const SEED: In<RandomFloat, i64> = In::new(2);
    /// The number drawn.
    pub const VALUE: Out<RandomFloat, f64> = Out::new(0);
    /// Its definition.
    pub const KIND: &NodeKind = &NodeKind {
        id: "koebi.value.random.float",
        name: "Random Value",
        family: Family::Value,
        inputs: &[
            MIN.decl("Min").initial(Initial::Float(0.0)),
            MAX.decl("Max").initial(Initial::Float(1.0)),
            SEED.decl("Seed").initial(Initial::Int(0)),
        ],
        outputs: &[VALUE.decl("Value")],
    };
}

/// A Random Value node of whole numbers.
pub mod int {
    use super::*;
    kind!(RandomInt);
    /// The least it gives.
    pub const MIN: In<RandomInt, i64> = In::new(0);
    /// The most it gives.
    pub const MAX: In<RandomInt, i64> = In::new(1);
    /// What it draws from: another seed, another value.
    pub const SEED: In<RandomInt, i64> = In::new(2);
    /// The whole number drawn.
    pub const VALUE: Out<RandomInt, i64> = Out::new(0);
    /// Its definition.
    pub const KIND: &NodeKind = &NodeKind {
        id: "koebi.value.random.int",
        name: "Random Value",
        family: Family::Value,
        inputs: &[
            MIN.decl("Min").initial(Initial::Int(0)),
            MAX.decl("Max").initial(Initial::Int(100)),
            SEED.decl("Seed").initial(Initial::Int(0)),
        ],
        outputs: &[VALUE.decl("Value")],
    };
}

/// A Random Value node of vectors.
pub mod vector {
    use super::*;
    kind!(RandomVector);
    /// The least it gives, component by component.
    pub const MIN: In<RandomVector, Vector> = In::new(0);
    /// The most it gives, component by component.
    pub const MAX: In<RandomVector, Vector> = In::new(1);
    /// What it draws from: another seed, another value.
    pub const SEED: In<RandomVector, i64> = In::new(2);
    /// The vector drawn.
    pub const VALUE: Out<RandomVector, Vector> = Out::new(0);
    /// Its definition.
    pub const KIND: &NodeKind = &NodeKind {
        id: "koebi.value.random.vector",
        name: "Random Value",
        family: Family::Value,
        inputs: &[
            MIN.decl("Min").initial(Initial::Vector(0.0, 0.0)),
            MAX.decl("Max").initial(Initial::Vector(1.0, 1.0)),
            SEED.decl("Seed").initial(Initial::Int(0)),
        ],
        outputs: &[VALUE.decl("Value")],
    };
}

/// A Random Value node of booleans.
pub mod boolean {
    use super::*;
    kind!(RandomBool);
    /// How often it gives true, from 0 to 1.
    pub const PROBABILITY: In<RandomBool, f64> = In::new(0);
    /// What it draws from: another seed, another value.
    pub const SEED: In<RandomBool, i64> = In::new(1);
    /// The boolean drawn.
    pub const VALUE: Out<RandomBool, bool> = Out::new(0);
    /// Its definition.
    pub const KIND: &NodeKind = &NodeKind {
        id: "koebi.value.random.bool",
        name: "Random Value",
        family: Family::Value,
        inputs: &[
            PROBABILITY
                .decl("Probability")
                .quantity(Quantity::Percent)
                .initial(Initial::Float(0.5)),
            SEED.decl("Seed").initial(Initial::Int(0)),
        ],
        outputs: &[VALUE.decl("Value")],
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_seed_gives_the_same_values_and_these_ones() {
        // Pinned: a change of generator or of arithmetic would change every document's values.
        assert_eq!(Rng::new(0).next_u64(), 0xe220_a839_7b1d_cdaf);
        assert_eq!(numbers(0, 0.0, 1.0), 0.883_310_808_213_642_6);
        assert_eq!(numbers(42, 0.0, 1.0), 0.741_564_878_771_823_3);
        assert_eq!(whole_numbers(7, 0, 100), 39);
        assert_eq!(
            vectors(3, Vector::ZERO, Vector::new(1.0, 1.0)),
            Vector::new(0.113_450_342_057_154_54, 0.700_293_513_592_902_4)
        );
        assert_eq!(numbers(0, 0.0, 1.0), numbers(0, 0.0, 1.0));
        assert_ne!(numbers(0, 0.0, 1.0), numbers(1, 0.0, 1.0));
    }

    #[test]
    fn values_stay_within_their_bounds() {
        for seed in -200..200 {
            let n = numbers(seed, -2.0, 3.0);
            assert!((-2.0..3.0).contains(&n), "{n}");
            let w = whole_numbers(seed, 5, -5);
            assert!((-5..=5).contains(&w), "{w}");
            let v = vectors(seed, Vector::new(0.0, 10.0), Vector::new(1.0, 20.0));
            assert!(
                (0.0..1.0).contains(&v.x) && (10.0..20.0).contains(&v.y),
                "{v:?}"
            );
        }
        // Every whole number of a small range comes, the ends included.
        let mut seen = [false; 3];
        for seed in 0..100 {
            let at = usize::try_from(whole_numbers(seed, 1, 3) - 1).unwrap();
            seen[at] = true;
        }
        assert_eq!(seen, [true; 3]);
        // The widest range, and one number.
        let _ = whole_numbers(3, i64::MIN, i64::MAX);
        assert_eq!(whole_numbers(3, 4, 4), 4);
        assert_eq!(numbers(3, 0.0, f64::INFINITY), 0.0);
    }

    #[test]
    fn booleans_follow_their_probability() {
        let trues = (0..1000).filter(|&seed| booleans(seed, 0.25)).count();
        assert!((200..300).contains(&trues), "{trues}");
        assert!((0..100).all(|seed| !booleans(seed, 0.0) && booleans(seed, 1.0)));
    }

    #[test]
    fn each_kind_computes_its_value_from_its_initial_values() {
        for &(ty, kind) in FAMILY.kinds {
            let read = |index: usize| kind.inputs.get(index).map(|input| input.initial.value());
            let value = computed(kind, 0, read).expect("a value");
            assert_eq!(value.socket_type(), Some(ty), "{}", kind.id);
            assert_eq!(computed(kind, 1, |_| None), None);
            // Muted, its Min; a boolean, nothing.
            assert_eq!(
                kind.muted_input(0),
                kind.inputs.iter().position(|input| input.name == "Min"),
                "{}",
                kind.id
            );
        }
        assert_eq!(boolean::KIND.muted_input(0), None);
    }
}

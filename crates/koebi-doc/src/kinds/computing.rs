//! What the kinds that compute their outputs from their inputs alone give: one function for
//! evaluation and for what an editor shows of an input such a node drives, so that they agree.

use super::{
    boolean_math, clamp, combine_color, combine_xy, compare, float_to_int, map_range, math, mix,
    random_value, separate_color, separate_xy, switch, vector_math,
};
use crate::kind::NodeKind;
use crate::value::Value;

/// The kinds that compute their outputs from their inputs alone, but for their families'.
const COMPUTING: [&str; 8] = [
    math::KIND.id,
    vector_math::KIND.id,
    map_range::KIND.id,
    clamp::KIND.id,
    combine_xy::KIND.id,
    separate_xy::KIND.id,
    float_to_int::KIND.id,
    boolean_math::KIND.id,
];

/// Whether nodes of `kind` compute their outputs from their inputs alone, which the graph then
/// decides: the Math, Vector Math, Map Range, Clamp, Mix, Combine XY, Separate XY, Float to
/// Integer, Combine and Separate RGB, HSV and OKLCH, Boolean Math, Compare, Switch and Random
/// Value nodes ([`computed`]).
pub(crate) fn computes(kind: &NodeKind) -> bool {
    COMPUTING.contains(&kind.id)
        || combine_color::is_one(kind)
        || separate_color::is_one(kind)
        || [mix::FAMILY, compare::FAMILY, random_value::FAMILY]
            .iter()
            .any(|family| family.type_of(kind).is_some())
        || switch::is_switch(kind)
}

/// What output `output` of a node of `kind` gives when the kind computes it from its inputs
/// alone ([`computes`]), `read` giving the value each input takes, asked only for those it
/// uses: one function for evaluation and for what an editor shows of an input the node drives,
/// so that they agree. `None` for another kind, or an output it does not have.
pub(crate) fn computed(
    kind: &NodeKind,
    output: usize,
    read: impl FnMut(usize) -> Option<Value>,
) -> Option<Value> {
    if kind.id == math::KIND.id {
        math::computed(output, read)
    } else if kind.id == vector_math::KIND.id {
        vector_math::computed(output, read)
    } else if kind.id == map_range::KIND.id {
        map_range::computed(output, read)
    } else if kind.id == clamp::KIND.id {
        clamp::computed(output, read)
    } else if kind.id == combine_xy::KIND.id {
        combine_xy::computed(output, read)
    } else if kind.id == separate_xy::KIND.id {
        separate_xy::computed(output, read)
    } else if kind.id == float_to_int::KIND.id {
        float_to_int::computed(output, read)
    } else if combine_color::is_one(kind) {
        combine_color::computed(kind, output, read)
    } else if separate_color::is_one(kind) {
        separate_color::computed(kind, output, read)
    } else if kind.id == boolean_math::KIND.id {
        boolean_math::computed(output, read)
    } else if switch::is_switch(kind) {
        switch::computed(output, read)
    } else if mix::FAMILY.type_of(kind).is_some() {
        mix::computed(kind, output, read)
    } else if random_value::FAMILY.type_of(kind).is_some() {
        random_value::computed(kind, output, read)
    } else {
        compare::computed(kind, output, read)
    }
}

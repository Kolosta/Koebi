//! Switch nodes (ADR 0039): a boolean, its Switch, chooses between two inputs of one type, its
//! False and its True, one kind per type ([`FAMILY`]), from booleans to layers. Evaluation
//! passes on what the chosen input takes, whatever it is; for the values, the editors' graph
//! reader chooses alike ([`crate::transforms`]). Muted, they give their False.

use super::*;
use crate::kind::KindFamily;
use crate::value::SocketType;

/// Declares the module of the Switch of one type: its sockets and its kind.
macro_rules! switch {
    ($module:ident, $marker:ident, $type:ty, $id:literal, $initial:expr, $what:literal) => {
        #[doc = concat!("A Switch of ", $what, ".")]
        pub mod $module {
            use super::*;
            kind!($marker);
            /// Which input it passes on: its True when it holds, else its False.
            pub const SWITCH: In<$marker, bool> = In::new(0);
            /// What it passes on while its Switch does not hold.
            pub const FALSE: In<$marker, $type> = In::new(1);
            /// What it passes on while its Switch holds.
            pub const TRUE: In<$marker, $type> = In::new(2);
            /// What the chosen input takes.
            pub const OUTPUT: Out<$marker, $type> = Out::new(0);
            /// Its definition.
            pub const KIND: &NodeKind = &NodeKind {
                id: $id,
                name: "Switch",
                family: Family::Logic,
                inputs: &[
                    SWITCH.decl("Switch").initial(Initial::Bool(false)),
                    FALSE.decl("False").initial($initial),
                    TRUE.decl("True").initial($initial),
                ],
                outputs: &[OUTPUT.decl("Output").muted(FALSE.index())],
            };
        }
    };
}

switch!(
    boolean,
    SwitchBool,
    bool,
    "koebi.logic.switch.bool",
    Initial::Bool(false),
    "booleans"
);
switch!(
    int,
    SwitchInt,
    i64,
    "koebi.logic.switch.int",
    Initial::Int(0),
    "whole numbers"
);
switch!(
    float,
    SwitchFloat,
    f64,
    "koebi.logic.switch.float",
    Initial::Float(0.0),
    "numbers"
);
switch!(
    vector,
    SwitchVector,
    Vector,
    "koebi.logic.switch.vector",
    Initial::Vector(0.0, 0.0),
    "vectors"
);
switch!(
    color,
    SwitchColor,
    LinearRgba,
    "koebi.logic.switch.color",
    BLACK,
    "colors"
);
switch!(
    transform,
    SwitchTransform,
    Affine,
    "koebi.logic.switch.transform",
    Initial::Identity,
    "transforms"
);
switch!(
    geometry,
    SwitchGeometry,
    Geometry,
    "koebi.logic.switch.geometry",
    Initial::None,
    "geometries"
);
switch!(
    paint,
    SwitchPaint,
    Paint,
    "koebi.logic.switch.paint",
    Initial::None,
    "paints"
);
switch!(
    layer,
    SwitchLayer,
    Layer,
    "koebi.logic.switch.layer",
    Initial::None,
    "layers"
);
switch!(
    coverage,
    SwitchCoverage,
    Coverage,
    "koebi.logic.switch.coverage",
    Initial::None,
    "coverages"
);

/// The Switch kinds, numbers first.
pub const FAMILY: &KindFamily = &KindFamily {
    name: "Switch",
    kinds: &[
        (SocketType::Float, float::KIND),
        (SocketType::Int, int::KIND),
        (SocketType::Bool, boolean::KIND),
        (SocketType::Vector, vector::KIND),
        (SocketType::Color, color::KIND),
        (SocketType::Transform, transform::KIND),
        (SocketType::Geometry, geometry::KIND),
        (SocketType::Paint, paint::KIND),
        (SocketType::Layer, layer::KIND),
        (SocketType::Coverage, coverage::KIND),
    ],
};

/// Whether `kind` is a Switch.
pub(crate) fn is_switch(kind: &NodeKind) -> bool {
    FAMILY.type_of(kind).is_some()
}

/// The input a Switch passes on as its Switch, `on`, holds or not.
pub(crate) const fn chosen(on: bool) -> usize {
    // Every Switch's sockets lie where the floats' do.
    if on {
        float::TRUE.index()
    } else {
        float::FALSE.index()
    }
}

/// What output `output` of a Switch gives, `read` giving the value each input takes: its
/// Switch read first, then the input it chooses alone. `None` for an output it does not have.
pub(crate) fn computed(
    output: usize,
    mut read: impl FnMut(usize) -> Option<Value>,
) -> Option<Value> {
    if output != float::OUTPUT.index() {
        return None;
    }
    let on = (read(float::SWITCH.index()).as_ref())
        .and_then(bool::from_value)
        .unwrap_or(false);
    read(chosen(on))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_switch_has_its_sockets_where_the_floats_lie() {
        for (ty, kind) in FAMILY.kinds {
            let names: Vec<_> = kind.inputs.iter().map(|input| input.name).collect();
            assert_eq!(names, ["Switch", "False", "True"], "{}", kind.id);
            assert_eq!(kind.inputs[0].ty, SocketType::Bool);
            assert_eq!((kind.inputs[1].ty, kind.inputs[2].ty), (*ty, *ty));
            assert_eq!(kind.outputs.len(), 1);
            assert_eq!(kind.outputs[0].ty, *ty);
            assert!(is_switch(kind));
        }
        assert!(!is_switch(math::KIND));
    }

    #[test]
    fn computed_reads_the_switch_then_the_chosen_input_alone() {
        let values = [Value::Bool(true), Value::Float(1.0), Value::Float(2.0)];
        let mut asked = Vec::new();
        let value = computed(0, |index| {
            asked.push(index);
            values.get(index).cloned()
        });
        assert_eq!(value, Some(Value::Float(2.0)));
        assert_eq!(asked, [0, 2]);
        assert_eq!(
            computed(0, |index| (index == 1).then_some(Value::Int(4))),
            Some(Value::Int(4))
        );
        assert_eq!(computed(1, |_| None), None);
    }
}

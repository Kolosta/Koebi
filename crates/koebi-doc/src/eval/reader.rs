//! The evaluator a graph keeps for its static reader ([`crate::transforms::input_value`]): it
//! gives the values the graph's nodes do not decide alone, those measured on a geometry
//! ([`crate::kinds::geometry_info`]). Made when first asked for, and kept from one read to the
//! next: a read after a change evaluates what changed, another one nothing.

use std::sync::{Mutex, PoisonError};

use super::{Evaluator, Out};
use crate::Value;
use crate::collection::Collections;
use crate::graph::{Graph, SocketRef};

/// A graph's, empty until it is asked something. Taken out while it evaluates: another read
/// meanwhile, on another thread, makes its own.
#[derive(Default)]
pub(crate) struct Reader(Mutex<Option<Box<Evaluator>>>);

/// A copy of a graph changes on its own: it starts without what the other's evaluated.
impl Clone for Reader {
    fn clone(&self) -> Self {
        Self::default()
    }
}

/// Shown alike whatever it evaluated: equal graphs show alike.
impl core::fmt::Debug for Reader {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Reader").finish_non_exhaustive()
    }
}

/// What a static read asks for.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Asked {
    /// What enters a single input.
    Input(SocketRef),
    /// What an output gives.
    Output(SocketRef),
}

impl Reader {
    /// The value of `asked` in `graph`, whose reader this is, as evaluation gives it: `None`
    /// when it is no value (a geometry, a layer, a paint). Collections change no value: they
    /// hide what is drawn alone.
    pub(crate) fn read(&self, graph: &Graph, asked: Asked) -> Option<Value> {
        let kept = || self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let mut evaluator = kept().take().unwrap_or_default();
        let is_behind = evaluator.seen != graph.clock();
        let context = evaluator.sync_with(graph, Collections::none());
        let out = match asked {
            Asked::Input(input) => evaluator.input(&context, input.node, input.index),
            Asked::Output(output) => evaluator.pull(&context, output.node, output.index).0,
        };
        if is_behind {
            evaluator.forget_dead(graph);
        }
        *kept() = Some(evaluator);
        match out {
            Out::Value(value) if !matches!(value, Value::None | Value::Geometry(_)) => Some(value),
            Out::Object(referred) => Some(Value::Object(Some(referred.object))),
            _ => None,
        }
    }
}

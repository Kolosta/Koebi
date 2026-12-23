//! The index of a token of the last group is evaluated well within the compiler's query depth
//! (#360): each group starts where the one before it ends, and a crate that read a late token
//! failed to build once that chain went deeper than the default limit of 128. This file lowers
//! the limit, so that the chain keeps a margin under the default.

#![recursion_limit = "96"]

use koebi_design::{DesignSystem, Resolve};
use koebi_tokens::{KOEBI, component};

/// Read through a generic reader, as styles do: the index is evaluated where the token is used.
fn dim(tokens: &impl Resolve) -> koebi_core::Color {
    tokens.get(component::TIMELINE_RANGE_DIM)
}

#[test]
fn a_token_of_the_last_group_is_read_under_a_lowered_query_depth() {
    let design = DesignSystem::new(&KOEBI).expect("Koebi's schema is valid");
    assert_eq!(dim(&design), design.get(component::TIMELINE_RANGE_DIM));
}

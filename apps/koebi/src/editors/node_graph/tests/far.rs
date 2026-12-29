//! The Node Graph over 2 000 nodes at far zooms (#519): steady frames that allocate nothing at
//! 100 %, 25 % and 5 % of the nodes' size, and the rows of the performance baseline
//! (`cargo xtask bench`, [`bench`]).

use std::time::Instant;

use super::Harness;
use super::detail::all_at;
use super::large::{SIZE, TWO_THOUSAND, graph_of};
use crate::bench::{FRAMES, WARM_UP, row};

/// The zooms measured, and how the baseline names them: the nodes at their size, a quarter of
/// it, a twentieth, where the whole graph is in sight.
const ZOOMS: [(f64, &str); 3] = [(1.0, "100 %"), (0.25, "25 %"), (0.05, "5 %")];

/// The Node Graph of [`TWO_THOUSAND`] nodes, every node laid out, in a window's size.
fn harness() -> Harness {
    Harness::sized(graph_of(TWO_THOUSAND), SIZE)
}

#[test]
fn steady_frames_of_two_thousand_nodes_allocate_nothing_at_any_zoom() {
    let mut harness = harness();
    for (zoom, name) in ZOOMS {
        all_at(&mut harness, zoom);
        for _ in 0..3 {
            harness.frame();
        }
        let (count, ()) = koebi_testkit::allocations(|| harness.frame());
        assert_eq!(
            count, 0,
            "a steady frame of 2 000 nodes at {name} allocates"
        );
    }
}

/// Measures the Node Graph over [`TWO_THOUSAND`] nodes: a steady frame on the middle of the
/// graph at each of [`ZOOMS`]. Prints the rows of the baseline.
pub(crate) fn bench() {
    let mut harness = harness();
    for (zoom, name) in ZOOMS {
        all_at(&mut harness, zoom);
        for _ in 0..WARM_UP {
            harness.frame();
        }
        let mut times = Vec::with_capacity(FRAMES);
        for _ in 0..FRAMES {
            let start = Instant::now();
            harness.frame();
            times.push(start.elapsed());
        }
        let name = format!("Node Graph, 2 000 nodes at {name}");
        row(&name, "CPU scene", &mut times, Some(&harness.scene));
    }
}

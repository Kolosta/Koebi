//! Where the Node Graph draws the nodes no one placed (ADR 0028, *Placement in the Node
//! Graph*): each to the left of what it feeds, level with the highest of them, in columns by
//! the longest path to what nothing reads; then pushed down below the nodes it would cover,
//! placed or laid out before it. The layout lives in the editor's view: the document never
//! changes for it.

use koebi_core::Vec2;
use koebi_doc::NodeId;

/// A node to lay out: its id, its place when someone gave it one (its top-left corner), and its
/// size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Item {
    pub(super) node: NodeId,
    pub(super) place: Option<Vec2>,
    pub(super) size: Vec2,
}

/// A link to lay out by: the node it leaves, the node it enters, the input it enters there and
/// its place among the links of that input.
pub(super) type Feed = (NodeId, NodeId, usize, usize);

/// Where an item goes beside what it feeds: the top of the highest consumer, then the input fed
/// there and the link's place on it.
type Anchor = (f32, usize, usize);

/// What laying out needs from one time to the next: its buffers, kept for the next time.
#[derive(Clone, Debug, Default)]
pub(super) struct Scratch {
    /// Each item's consumers, as indices (from, to) with the input and the link's place on it,
    /// sorted by `from`.
    feeds: Vec<(usize, usize, usize, usize)>,
    depths: Vec<u32>,
    /// The depth-first walk: indices still to finish.
    stack: Vec<(usize, usize)>,
    order: Vec<usize>,
    /// Each item's anchor this time.
    wanted: Vec<Anchor>,
    /// Whether each item has its place already.
    done: Vec<bool>,
    /// The items with their place, by their top.
    stacked: Vec<usize>,
}

/// Lays out `items`, sorted by node, linked by `feeds`, `gaps` apart (between columns, between
/// the nodes of a column): writes each item's top-left corner in `places`, in the items' order.
/// Placed items keep their place, which must be finite. The same items and feeds, in any order,
/// give the same places.
pub(super) fn lay_out(
    items: &[Item],
    feeds: &[Feed],
    gaps: [f32; 2],
    scratch: &mut Scratch,
    places: &mut Vec<Vec2>,
) {
    debug_assert!(
        items.windows(2).all(|pair| pair[0].node < pair[1].node),
        "sorted items"
    );
    let index = |node: NodeId| items.binary_search_by_key(&node, |item| item.node).ok();
    scratch.feeds.clear();
    scratch.feeds.extend(
        feeds
            .iter()
            .filter_map(|&(from, to, input, order)| Some((index(from)?, index(to)?, input, order)))
            .filter(|(from, to, ..)| from != to),
    );
    scratch.feeds.sort_unstable();
    depths(items.len(), scratch);
    places.clear();
    places.extend(items.iter().map(|item| item.place.unwrap_or(Vec2::ZERO)));
    // Unplaced items by depth, those nothing reads first: each comes after what it feeds.
    scratch.order.clear();
    scratch
        .order
        .extend((0..items.len()).filter(|&at| items[at].place.is_none()));
    let depths = &scratch.depths;
    scratch.order.sort_by_key(|&at| (depths[at], at));
    let [across, down] = gaps;
    let tallest = items.iter().map(|item| item.size.y).fold(0.0, f32::max);
    let done = &mut scratch.done;
    done.clear();
    done.extend(items.iter().map(|item| item.place.is_some()));
    scratch.stacked.clear();
    scratch
        .stacked
        .extend((0..items.len()).filter(|&at| done[at]));
    scratch
        .stacked
        .sort_by(|&a, &b| places[a].y.total_cmp(&places[b].y).then(a.cmp(&b)));
    scratch.wanted.clear();
    scratch.wanted.resize(items.len(), (0.0, 0, 0));
    let mut start = 0;
    while start < scratch.order.len() {
        let depth = scratch.depths[scratch.order[start]];
        let end = start
            + scratch.order[start..]
                .iter()
                .take_while(|&&at| scratch.depths[at] == depth)
                .count();
        // Each one's place beside what it feeds: left of all of them, level with the highest.
        for &at in &scratch.order[start..end] {
            let consumers = consumers_of(&scratch.feeds, at);
            let mut right = None::<f32>;
            let mut wanted = None::<Anchor>;
            for &(_, to, input, order) in consumers.iter().filter(|(_, to, ..)| done[*to]) {
                let left = places[to].x - across;
                right = Some(right.map_or(left, |right| right.min(left)));
                let candidate = (places[to].y, input, order);
                if wanted.is_none_or(|wanted| earlier(candidate, wanted).is_lt()) {
                    wanted = Some(candidate);
                }
            }
            // What nothing reads goes in the first column, at the right.
            places[at].x = right.unwrap_or(0.0) - items[at].size.x;
            scratch.wanted[at] = wanted.unwrap_or((0.0, 0, 0));
        }
        // Down the column in the order of what they feed, each below what it would cover.
        let wanted = &scratch.wanted;
        scratch.order[start..end].sort_by(|&a, &b| earlier(wanted[a], wanted[b]).then(a.cmp(&b)));
        for &at in &scratch.order[start..end] {
            places[at].y = wanted[at].0;
            settle(items, places, &scratch.stacked, (at, tallest), down);
            let stacked = &mut scratch.stacked;
            let below = stacked.partition_point(|&other| places[other].y <= places[at].y);
            stacked.insert(below, at);
            done[at] = true;
        }
        start = end;
    }
}

/// How anchor `a` compares with anchor `b`: higher first, then by input and by place on it.
fn earlier(a: Anchor, b: Anchor) -> core::cmp::Ordering {
    a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2))
}

/// The feeds out of item `at`: what it feeds.
fn consumers_of(
    feeds: &[(usize, usize, usize, usize)],
    at: usize,
) -> &[(usize, usize, usize, usize)] {
    let first = feeds.partition_point(|&(from, ..)| from < at);
    let last = feeds.partition_point(|&(from, ..)| from <= at);
    &feeds[first..last]
}

/// Each item's depth: 0 for what nothing reads, else one more than the deepest of what it
/// feeds. A feed closing a cycle counts for nothing.
fn depths(count: usize, scratch: &mut Scratch) {
    const UNSEEN: u32 = u32::MAX;
    const WALKING: u32 = u32::MAX - 1;
    scratch.depths.clear();
    scratch.depths.resize(count, UNSEEN);
    for root in 0..count {
        if scratch.depths[root] != UNSEEN {
            continue;
        }
        scratch.stack.clear();
        scratch.stack.push((root, 0));
        scratch.depths[root] = WALKING;
        while let Some(&mut (at, ref mut next)) = scratch.stack.last_mut() {
            let consumers = consumers_of(&scratch.feeds, at);
            if let Some(&(_, to, ..)) = consumers.get(*next) {
                *next += 1;
                if scratch.depths[to] == UNSEEN {
                    scratch.depths[to] = WALKING;
                    scratch.stack.push((to, 0));
                }
                continue;
            }
            let depth = consumers
                .iter()
                .map(|&(_, to, ..)| scratch.depths[to])
                .filter(|&depth| depth < WALKING)
                .map(|depth| depth + 1)
                .max()
                .unwrap_or(0);
            scratch.depths[at] = depth;
            scratch.stack.pop();
        }
    }
}

/// Pushes item `at` down below every item of `stacked` (those with their place, by their top)
/// it would cover, `down` apart; `tallest` is the height of the tallest item.
///
/// One sweep down `stacked` is enough: the item only goes lower, so what lay above it stays
/// above, and what starts lower than its bottom plus the gap cannot touch it.
fn settle(
    items: &[Item],
    places: &mut [Vec2],
    stacked: &[usize],
    (at, tallest): (usize, f32),
    down: f32,
) {
    let size = items[at].size;
    let (left, right) = (places[at].x, places[at].x + size.x);
    let mut top = places[at].y;
    // What starts higher than this ends above the item, the gap included.
    let first = stacked.partition_point(|&other| places[other].y < top - tallest - down);
    for &other in &stacked[first..] {
        let (min, other_size) = (places[other], items[other].size);
        if min.y >= top + size.y + down {
            break;
        }
        let is_beside = min.x < right && left < min.x + other_size.x;
        if is_beside && top < min.y + other_size.y + down {
            top = min.y + other_size.y + down;
        }
    }
    places[at].y = top;
}

#[cfg(test)]
mod tests {
    use koebi_core::Rect;

    use super::*;

    const GAPS: [f32; 2] = [40.0, 10.0];

    fn item(node: u64, size: (f32, f32)) -> Item {
        Item {
            node: NodeId(node),
            place: None,
            size: Vec2::new(size.0, size.1),
        }
    }

    fn laid(items: &[Item], feeds: &[Feed]) -> Vec<Vec2> {
        let mut places = Vec::new();
        lay_out(items, feeds, GAPS, &mut Scratch::default(), &mut places);
        places
    }

    fn feed(from: u64, to: u64, input: usize) -> Feed {
        (NodeId(from), NodeId(to), input, 0)
    }

    /// Whether two of `places` of `items` overlap or lie nearer than the gap one above the
    /// other; the first such pair.
    fn overlapping(items: &[Item], places: &[Vec2]) -> Option<(usize, usize)> {
        let rect = |at: usize| Rect::from_origin_size(places[at], items[at].size);
        (0..items.len()).find_map(|a| {
            (0..a)
                .find(|&b| {
                    let (a, b) = (rect(a), rect(b));
                    a.min.x < b.max.x
                        && b.min.x < a.max.x
                        && a.min.y < b.max.y + GAPS[1]
                        && b.min.y < a.max.y + GAPS[1]
                })
                .map(|b| (a, b))
        })
    }

    #[test]
    fn nodes_lie_left_of_what_they_feed_in_columns_by_depth() {
        // 1 feeds 3, 2 feeds 3 and 4, 4 feeds 3: 3 reads them all.
        let items = [
            item(1, (100.0, 50.0)),
            item(2, (80.0, 30.0)),
            item(3, (120.0, 60.0)),
            item(4, (90.0, 40.0)),
        ];
        let feeds = [feed(1, 3, 0), feed(2, 3, 1), feed(2, 4, 0), feed(4, 3, 2)];
        let places = laid(&items, &feeds);
        // 3 at the right of the first column, 4 and 1 in the second, 2 in the third, left of
        // both 3 and 4.
        assert_eq!(places[2], Vec2::new(-120.0, 0.0));
        let right = |at: usize| places[at].x + items[at].size.x;
        assert_eq!(right(0), -160.0);
        assert_eq!(right(3), -160.0);
        assert_eq!(right(1), places[3].x - 40.0);
        // 1 feeds 3's first input, 4 its third: 1 above 4, 10 apart.
        assert_eq!(places[0].y, 0.0);
        assert_eq!(places[3].y, 60.0);
    }

    #[test]
    fn placed_nodes_stay_and_the_others_go_around_them() {
        let mut items = [
            item(1, (100.0, 50.0)),
            item(2, (100.0, 50.0)),
            item(3, (100.0, 50.0)),
        ];
        // 3 placed far away; 1 placed where 2 would go, left of 3.
        items[2].place = Some(Vec2::new(500.0, 300.0));
        items[0].place = Some(Vec2::new(360.0, 280.0));
        let places = laid(&items, &[feed(2, 3, 0)]);
        assert_eq!(places[2], Vec2::new(500.0, 300.0));
        assert_eq!(places[0], Vec2::new(360.0, 280.0));
        // 2 left of 3, pushed below 1.
        assert_eq!(places[1], Vec2::new(360.0, 340.0));
    }

    #[test]
    fn a_cycle_and_a_link_to_a_missing_node_lay_out_once() {
        let items = [item(1, (50.0, 20.0)), item(2, (50.0, 20.0))];
        let places = laid(
            &items,
            &[feed(1, 2, 0), feed(2, 1, 0), feed(2, 9, 0), feed(1, 1, 0)],
        );
        // The walk from 1 meets 2, whose feed back to 1 counts for nothing: 2 reads 1.
        assert_eq!(places[1], Vec2::new(-50.0, 0.0));
        assert_eq!(places[0], Vec2::new(-140.0, 0.0));
    }

    #[test]
    fn what_nothing_reads_stacks_in_the_first_column() {
        let items = [
            item(1, (50.0, 20.0)),
            item(2, (70.0, 30.0)),
            item(3, (60.0, 25.0)),
        ];
        let places = laid(&items, &[]);
        assert_eq!(
            places,
            [
                Vec2::new(-50.0, 0.0),
                Vec2::new(-70.0, 30.0),
                Vec2::new(-60.0, 70.0)
            ]
        );
    }

    #[test]
    fn the_links_into_one_input_lay_out_in_their_order() {
        // 1 and 2 both feed 3's first input, 2 first.
        let items = [
            item(1, (50.0, 20.0)),
            item(2, (50.0, 20.0)),
            item(3, (50.0, 20.0)),
        ];
        let feeds = [(NodeId(1), NodeId(3), 0, 1), (NodeId(2), NodeId(3), 0, 0)];
        let places = laid(&items, &feeds);
        assert_eq!(places[1].y, 0.0);
        assert_eq!(places[0].y, 30.0);
    }

    #[test]
    fn the_order_of_the_feeds_changes_nothing() {
        let items: Vec<_> = (1..=12_u16)
            .map(|node| {
                let size = (40.0 + 5.0 * f32::from(node), 20.0 + f32::from(node));
                item(u64::from(node), size)
            })
            .collect();
        let mut feeds: Vec<_> = (1..12_u16)
            .map(|node| {
                feed(
                    u64::from(node),
                    u64::from(12 - node / 4),
                    usize::from(node % 3),
                )
            })
            .collect();
        let places = laid(&items, &feeds);
        feeds.reverse();
        feeds.swap(1, 7);
        assert_eq!(laid(&items, &feeds), places);
    }

    #[test]
    fn thousands_of_nodes_into_one_input_stack_without_overlapping() {
        // Each object feeds the merge, each shape its object: as a page of 2000 objects.
        const OBJECTS: u16 = 2000;
        let merge = item(0, (140.0, 60.0));
        let items: Vec<_> = core::iter::once(merge)
            .chain(
                (1..=2 * OBJECTS)
                    .map(|node| item(u64::from(node), (140.0, 30.0 + f32::from(node % 3)))),
            )
            .collect();
        let feeds: Vec<_> = (1..=OBJECTS)
            .flat_map(|object| {
                [
                    (
                        NodeId(u64::from(object)),
                        NodeId(0),
                        0,
                        usize::from(object - 1),
                    ),
                    feed(u64::from(OBJECTS + object), u64::from(object), 0),
                ]
            })
            .collect();
        let places = laid(&items, &feeds);
        assert_eq!(overlapping(&items, &places), None);
        // In the links' order, down the column.
        assert!(places[1].y < places[2].y && places[2].y < places[3].y);
    }
}

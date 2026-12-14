//! Dependencies between work items: "this item is blocked by that one", and when an item is
//! blocked.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::ids::ItemId;
use crate::item::ItemStatus;

/// Who recorded a dependency. An importer replaces only its own edges, so an edge a person added
/// survives every import.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DependencySource {
    /// A person added it.
    Manual,
    /// An importer reported it.
    Imported,
}

/// An edge of a project's work graph: `item` is blocked by `blocked_by`. Both are items of one
/// project, and a pair has at most one edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Dependency {
    /// The item that waits.
    pub item: ItemId,
    /// The item it waits for.
    pub blocked_by: ItemId,
    /// Who recorded it.
    pub source: DependencySource,
}

/// Why an edge may not be added.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum DependencyRefused {
    /// The item would wait for itself.
    #[error("an item cannot be blocked by itself")]
    SelfDependency,
    /// The item it would wait for already waits for it, directly or through other items.
    #[error(
        "the blocker already waits for this item, directly or through other items, so the two would wait for each other for ever"
    )]
    Cycle,
}

/// Decides whether `edge` may join `graph`, the project's edges of both sources: it may not make an
/// item wait for itself, and it may not close a cycle — that is, `edge.blocked_by` may not already
/// wait, through any chain of edges, for `edge.item`.
///
/// # Errors
/// [`DependencyRefused`] naming why not.
pub fn add_dependency(graph: &[Dependency], edge: &Dependency) -> Result<(), DependencyRefused> {
    if edge.item == edge.blocked_by {
        return Err(DependencyRefused::SelfDependency);
    }
    if waits_for(graph, edge.blocked_by, edge.item) {
        return Err(DependencyRefused::Cycle);
    }
    Ok(())
}

/// Whether `from` waits for `target` through a chain of one or more edges.
fn waits_for(graph: &[Dependency], from: ItemId, target: ItemId) -> bool {
    let mut seen = BTreeSet::from([from]);
    let mut stack = vec![from];
    while let Some(current) = stack.pop() {
        for edge in graph.iter().filter(|edge| edge.item == current) {
            if edge.blocked_by == target {
                return true;
            }
            if seen.insert(edge.blocked_by) {
                stack.push(edge.blocked_by);
            }
        }
    }
    false
}

/// Whether an item no longer blocks the items that wait for it: it is done, it was dropped and so
/// will never be done, or its tracker closed it.
pub fn stops_blocking(status: ItemStatus, closed: bool) -> bool {
    matches!(status, ItemStatus::Done | ItemStatus::Dropped) || closed
}

/// The items `item` waits for that still block it, in id order. `state` gives an item's status and
/// whether its tracker closed it; an item it does not know blocks nothing. An item is blocked while
/// this list is not empty.
pub fn blockers<F>(item: ItemId, graph: &[Dependency], state: F) -> Vec<ItemId>
where
    F: Fn(ItemId) -> Option<(ItemStatus, bool)>,
{
    let waiting: BTreeSet<ItemId> = graph
        .iter()
        .filter(|edge| edge.item == item)
        .map(|edge| edge.blocked_by)
        .filter(|blocker| {
            state(*blocker).is_some_and(|(status, closed)| !stops_blocking(status, closed))
        })
        .collect();
    waiting.into_iter().collect()
}

/// An edge that a drop into another item takes away, and the edge that takes its place, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HandedOver {
    /// The edge on which an item waited for the dropped item.
    pub removed: Dependency,
    /// The person's edge on which it now waits for the item the dropped one went into.
    pub added: Option<Dependency>,
}

/// What dropping `dropped` into `into`, the item that carries its work on, does to `graph`: every
/// edge on which an item waits for `dropped` goes, and in its place the item waits for `into`, as
/// an edge of the person whose link dropped it, so that no import takes it away. An edge that
/// would make an item wait for itself, repeat an edge the graph has, or close a cycle is not
/// added. The edges `dropped` itself waits on are left as they are. In the order of `graph`.
pub fn hand_over(graph: &[Dependency], dropped: ItemId, into: ItemId) -> Vec<HandedOver> {
    let mut after: Vec<Dependency> = graph
        .iter()
        .filter(|edge| edge.blocked_by != dropped)
        .copied()
        .collect();
    let mut handed = Vec::new();
    for removed in graph.iter().filter(|edge| edge.blocked_by == dropped) {
        let candidate = Dependency {
            item: removed.item,
            blocked_by: into,
            source: DependencySource::Manual,
        };
        let repeated = after
            .iter()
            .any(|edge| edge.item == candidate.item && edge.blocked_by == into);
        let added = (!repeated && add_dependency(&after, &candidate).is_ok()).then_some(candidate);
        after.extend(added);
        handed.push(HandedOver {
            removed: *removed,
            added,
        });
    }
    handed
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn edge(item: u64, blocked_by: u64, source: DependencySource) -> Dependency {
        Dependency {
            item: ItemId(item),
            blocked_by: ItemId(blocked_by),
            source,
        }
    }

    fn manual(item: u64, blocked_by: u64) -> Dependency {
        edge(item, blocked_by, DependencySource::Manual)
    }

    fn imported(item: u64, blocked_by: u64) -> Dependency {
        edge(item, blocked_by, DependencySource::Imported)
    }

    #[test]
    fn an_item_cannot_wait_for_itself() {
        assert_eq!(
            add_dependency(&[], &manual(1, 1)),
            Err(DependencyRefused::SelfDependency)
        );
    }

    #[test]
    fn a_chain_refuses_the_edge_that_would_close_it() {
        let chain = [manual(1, 2), imported(2, 3), manual(3, 4)];
        assert_eq!(
            add_dependency(&chain, &manual(4, 1)),
            Err(DependencyRefused::Cycle)
        );
        assert_eq!(
            add_dependency(&chain, &imported(4, 2)),
            Err(DependencyRefused::Cycle)
        );
        assert_eq!(add_dependency(&chain, &manual(1, 4)), Ok(()));
        assert_eq!(add_dependency(&chain, &manual(5, 1)), Ok(()));
    }

    #[test]
    fn a_diamond_is_no_cycle_but_its_closing_edge_is() {
        let diamond = [manual(1, 2), manual(1, 3), imported(2, 4), imported(3, 4)];
        assert_eq!(add_dependency(&diamond, &manual(2, 3)), Ok(()));
        assert_eq!(add_dependency(&diamond, &manual(1, 4)), Ok(()));
        assert_eq!(
            add_dependency(&diamond, &manual(4, 1)),
            Err(DependencyRefused::Cycle)
        );
        assert_eq!(
            add_dependency(&diamond, &imported(4, 3)),
            Err(DependencyRefused::Cycle)
        );
    }

    #[test]
    fn a_three_cycle_is_refused_over_both_kinds_of_edge() {
        let two = [imported(1, 2), manual(2, 3)];
        assert_eq!(
            add_dependency(&two, &manual(3, 1)),
            Err(DependencyRefused::Cycle)
        );
        assert_eq!(
            add_dependency(&two, &imported(3, 1)),
            Err(DependencyRefused::Cycle)
        );
    }

    #[test]
    fn a_graph_with_loops_elsewhere_is_still_walked_to_the_end() {
        let graph = [manual(1, 2), manual(2, 1), manual(3, 4)];
        assert_eq!(add_dependency(&graph, &manual(4, 5)), Ok(()));
        assert_eq!(
            add_dependency(&graph, &manual(4, 3)),
            Err(DependencyRefused::Cycle)
        );
    }

    #[test]
    fn an_item_is_blocked_while_a_blocker_is_neither_done_nor_dropped_nor_closed() {
        let graph = [
            manual(1, 2),
            imported(1, 3),
            manual(1, 4),
            manual(1, 5),
            manual(6, 2),
        ];
        let states: BTreeMap<ItemId, (ItemStatus, bool)> = BTreeMap::from([
            (ItemId(2), (ItemStatus::Open, false)),
            (ItemId(3), (ItemStatus::Done, false)),
            (ItemId(4), (ItemStatus::Claimed, true)),
            (ItemId(5), (ItemStatus::Dropped, false)),
        ]);
        let state = |id: ItemId| states.get(&id).copied();
        assert_eq!(blockers(ItemId(1), &graph, state), [ItemId(2)]);
        assert_eq!(blockers(ItemId(2), &graph, state), []);
        assert_eq!(blockers(ItemId(9), &graph, state), []);
        assert!(stops_blocking(ItemStatus::Done, false));
        assert!(stops_blocking(ItemStatus::Open, true));
        assert!(!stops_blocking(ItemStatus::Claimed, false));
    }

    #[test]
    fn a_drop_into_another_item_hands_it_every_wait_that_would_not_wait_for_itself_twice_or_in_a_circle()
     {
        let graph = [
            manual(1, 2),
            manual(1, 5),
            manual(2, 6),
            imported(3, 2),
            manual(4, 1),
            manual(4, 2),
            manual(5, 2),
            manual(7, 8),
        ];
        let moved = |removed: Dependency, added: Option<Dependency>| HandedOver { removed, added };
        assert_eq!(
            hand_over(&graph, ItemId(2), ItemId(1)),
            [
                moved(manual(1, 2), None),
                moved(imported(3, 2), Some(manual(3, 1))),
                moved(manual(4, 2), None),
                moved(manual(5, 2), None),
            ]
        );
    }
}

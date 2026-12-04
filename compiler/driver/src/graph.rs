//! Termination-insensitive control dependence on entry-reachable normal flow.
//! Cleanup and imaginary edges must be removed by the caller. A reachable region
//! with no path to a terminal is reported explicitly instead of inventing exits.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
pub struct ControlDependence {
    pub status: String,
    pub reachable_blocks: Vec<usize>,
    pub nonterminating_blocks: Vec<usize>,
    pub edges: Vec<ControlEdge>,
    #[serde(default)]
    pub requirements: Vec<ControlRequirement>,
}

#[derive(Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct ControlEdge {
    pub controller: usize,
    pub dependent: usize,
}

#[derive(Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct ControlRequirement {
    pub controller: usize,
    pub dependent: usize,
    pub successor: usize,
}

pub fn control_dependence(successors: &[Vec<usize>], entry: usize) -> ControlDependence {
    let count = successors.len();
    let reachable = reachable_from(successors, [entry]);
    let mut reverse = vec![Vec::new(); count];
    for &from in &reachable {
        for &to in &successors[from] {
            reverse[to].push(from);
        }
    }
    let terminals: Vec<_> = reachable
        .iter()
        .copied()
        .filter(|&node| successors[node].is_empty())
        .collect();
    let exit_reachable = reachable_from(&reverse, terminals.iter().copied());
    let nonterminating_blocks: Vec<_> = reachable.difference(&exit_reachable).copied().collect();
    if !nonterminating_blocks.is_empty() {
        return ControlDependence {
            status: "unavailable_nonterminating_region".into(),
            reachable_blocks: reachable.into_iter().collect(),
            nonterminating_blocks,
            edges: Vec::new(),
            requirements: Vec::new(),
        };
    }

    let exit = count;
    let mut all = reachable.clone();
    all.insert(exit);
    let mut postdom = vec![all; count + 1];
    postdom[exit] = BTreeSet::from([exit]);
    loop {
        let mut changed = false;
        for &node in &reachable {
            let next = if successors[node].is_empty() {
                vec![exit]
            } else {
                successors[node].clone()
            };
            let mut intersection = postdom[next[0]].clone();
            for &successor in &next[1..] {
                intersection.retain(|candidate| postdom[successor].contains(candidate));
            }
            intersection.insert(node);
            if intersection != postdom[node] {
                postdom[node] = intersection;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    let mut edges = BTreeSet::new();
    let mut requirements = BTreeSet::new();
    for &controller in &reachable {
        for &successor in &successors[controller] {
            for &dependent in &postdom[successor] {
                // Not *strictly* postdominating the controller permits the
                // self-dependence of a loop condition.
                if dependent != exit
                    && (dependent == controller || !postdom[controller].contains(&dependent))
                {
                    edges.insert((controller, dependent));
                    requirements.insert((controller, dependent, successor));
                }
            }
        }
    }
    ControlDependence {
        status: "complete".into(),
        reachable_blocks: reachable.into_iter().collect(),
        nonterminating_blocks,
        requirements: requirements
            .into_iter()
            .map(|(controller, dependent, successor)| ControlRequirement {
                controller,
                dependent,
                successor,
            })
            .collect(),
        edges: edges
            .into_iter()
            .map(|(controller, dependent)| ControlEdge {
                controller,
                dependent,
            })
            .collect(),
    }
}

fn reachable_from(graph: &[Vec<usize>], start: impl IntoIterator<Item = usize>) -> BTreeSet<usize> {
    let mut seen = BTreeSet::new();
    let mut queue: Vec<_> = start.into_iter().collect();
    while let Some(node) = queue.pop() {
        if seen.insert(node) {
            queue.extend(graph[node].iter().copied());
        }
    }
    seen
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edges(graph: &[Vec<usize>]) -> Vec<(usize, usize)> {
        let result = control_dependence(graph, 0);
        assert_eq!(result.status, "complete");
        result
            .edges
            .into_iter()
            .map(|edge| (edge.controller, edge.dependent))
            .collect()
    }

    #[test]
    fn straight_line_has_no_control_dependence() {
        assert!(edges(&[vec![1], vec![2], vec![]]).is_empty());
    }

    #[test]
    fn diamond_excludes_the_join() {
        assert_eq!(
            edges(&[vec![1, 2], vec![3], vec![3], vec![]]),
            [(0, 1), (0, 2)]
        );
    }

    #[test]
    fn separate_returns_share_a_virtual_exit() {
        assert_eq!(edges(&[vec![1, 2], vec![], vec![]]), [(0, 1), (0, 2)]);
    }

    #[test]
    fn nested_branch_has_separate_controllers() {
        assert_eq!(
            edges(&[vec![1, 4], vec![2, 3], vec![4], vec![4], vec![]]),
            [(0, 1), (1, 2), (1, 3)]
        );
    }

    #[test]
    fn loop_condition_controls_itself_and_its_body() {
        assert_eq!(edges(&[vec![1, 2], vec![0], vec![]]), [(0, 0), (0, 1)]);
    }

    #[test]
    fn unreachable_blocks_are_excluded() {
        let result = control_dependence(&[vec![1], vec![], vec![2]], 0);
        assert_eq!(result.reachable_blocks, [0, 1]);
        assert!(result.edges.is_empty());
    }

    #[test]
    fn nonterminating_regions_are_not_assigned_fictitious_dependencies() {
        for graph in [vec![vec![0]], vec![vec![1, 2], vec![1], vec![]]] {
            let result = control_dependence(&graph, 0);
            assert_eq!(result.status, "unavailable_nonterminating_region");
            assert!(!result.nonterminating_blocks.is_empty());
            assert!(result.edges.is_empty());
        }
    }
}

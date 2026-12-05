//! Preference and Pareto fronts for a fixed set of measured branch objectives.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use crate::feedback::BranchGoalId;

pub type FitnessVector<G = BranchGoalId> = BTreeMap<G, (usize, u64)>;

pub struct Individual<'a, G = BranchGoalId> {
    pub id: u64,
    pub statements: usize,
    pub fitness: &'a FitnessVector<G>,
}

/// One measured representative of each objective enters front zero. Rank the
/// remaining candidates by Pareto dominance; length and ID break ranking ties.
pub fn preference_fronts<G: Ord>(
    individuals: &[Individual<'_, G>],
    goals: &BTreeSet<G>,
) -> Vec<Vec<u64>> {
    let order = |individual: &Individual<'_, G>| (individual.statements, individual.id);
    let preferred: BTreeSet<_> = goals
        .iter()
        .filter_map(|goal| {
            individuals
                .iter()
                .filter_map(|individual| {
                    let fitness = individual.fitness.get(goal)?;
                    Some((*fitness, order(individual)))
                })
                .min()
                .map(|(_, (_, id))| id)
        })
        .collect();
    let mut sorted: Vec<_> = individuals.iter().collect();
    sorted.sort_by_key(|individual| order(individual));
    let mut fronts = vec![
        sorted
            .iter()
            .filter(|individual| preferred.contains(&individual.id))
            .map(|individual| individual.id)
            .collect(),
    ];
    sorted.retain(|individual| !preferred.contains(&individual.id));

    let mut dominates = vec![Vec::new(); sorted.len()];
    let mut dominated_by = vec![0; sorted.len()];
    for (left, individual) in sorted.iter().enumerate() {
        for right in left + 1..sorted.len() {
            match dominance(individual, sorted[right], goals) {
                Some(Ordering::Less) => {
                    dominates[left].push(right);
                    dominated_by[right] += 1;
                }
                Some(Ordering::Greater) => {
                    dominates[right].push(left);
                    dominated_by[left] += 1;
                }
                _ => {}
            }
        }
    }

    let mut front: Vec<_> = (0..sorted.len())
        .filter(|&i| dominated_by[i] == 0)
        .collect();
    while !front.is_empty() {
        fronts.push(front.iter().map(|&index| sorted[index].id).collect());
        let mut next = Vec::new();
        for index in front {
            for &dominated in &dominates[index] {
                dominated_by[dominated] -= 1;
                if dominated_by[dominated] == 0 {
                    next.push(dominated);
                }
            }
        }
        next.sort_unstable();
        front = next;
    }
    fronts
}

/// Order each front by the largest number of objectives on which any peer
/// improves on the individual. Keep the existing length/ID order on ties.
pub fn sort_by_subvector_dominance<G: Ord>(
    fronts: &mut [Vec<u64>],
    individuals: &[Individual<'_, G>],
    goals: &BTreeSet<G>,
) {
    let fitness: BTreeMap<_, _> = individuals
        .iter()
        .map(|individual| (individual.id, individual.fitness))
        .collect();
    for front in fronts {
        let scores: BTreeMap<_, _> = front
            .iter()
            .map(|&id| {
                let worst = front
                    .iter()
                    .map(|other| {
                        goals
                            .iter()
                            .filter(|goal| {
                                compare(fitness[other].get(goal), fitness[&id].get(goal))
                                    == Ordering::Less
                            })
                            .count()
                    })
                    .max()
                    .unwrap_or(0);
                (id, worst)
            })
            .collect();
        front.sort_by_key(|id| scores[id]);
    }
}

fn dominance<G: Ord>(
    left: &Individual<'_, G>,
    right: &Individual<'_, G>,
    goals: &BTreeSet<G>,
) -> Option<Ordering> {
    let mut order = Ordering::Equal;
    for goal in goals {
        // A missing measurement ranks behind a measured one, but is never
        // represented by a numeric distance or used as a preference winner.
        let direction = compare(left.fitness.get(goal), right.fitness.get(goal));
        if direction != Ordering::Equal {
            if order != Ordering::Equal && direction != order {
                return None;
            }
            order = direction;
        }
    }
    Some(order)
}

fn compare(left: Option<&(usize, u64)>, right: Option<&(usize, u64)>) -> Ordering {
    match (left, right) {
        (Some(left), Some(right)) => left.cmp(right),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

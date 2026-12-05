//! Preference and Pareto fronts for a fixed set of measured branch objectives.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use crate::feedback::BranchGoalId;

pub type FitnessVector = BTreeMap<BranchGoalId, (usize, u64)>;

pub struct Individual<'a> {
    pub id: u64,
    pub statements: usize,
    pub fitness: &'a FitnessVector,
}

/// One measured representative of each objective enters front zero. Rank the
/// remaining candidates by Pareto dominance; length and ID break ranking ties.
pub fn preference_fronts(
    individuals: &[Individual<'_>],
    goals: &BTreeSet<BranchGoalId>,
) -> Vec<Vec<u64>> {
    let order = |individual: &Individual<'_>| (individual.statements, individual.id);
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

fn dominance(
    left: &Individual<'_>,
    right: &Individual<'_>,
    goals: &BTreeSet<BranchGoalId>,
) -> Option<Ordering> {
    let mut order = Ordering::Equal;
    for goal in goals {
        // A missing measurement ranks behind a measured one, but is never
        // represented by a numeric distance or used as a preference winner.
        let direction = match (left.fitness.get(goal), right.fitness.get(goal)) {
            (Some(left), Some(right)) => left.cmp(right),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        };
        if direction != Ordering::Equal {
            if order != Ordering::Equal && direction != order {
                return None;
            }
            order = direction;
        }
    }
    Some(order)
}

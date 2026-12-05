use std::collections::{BTreeMap, BTreeSet};

use rusty_unit_core::feedback::BranchGoalId;
use rusty_unit_core::selection::{
    FitnessVector, Individual, preference_fronts, sort_by_subvector_dominance,
};
use serde::Serialize;

use crate::evaluation::{BatchEvaluation, CaseOutcome, MatchArmGoalId};
use crate::{Callable, Candidate, SavedProgram};

const PARENT_LIMIT: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Goal {
    Branch(BranchGoalId),
    MatchArm(MatchArmGoalId),
}

struct Member {
    id: u64,
    statements: usize,
    fitness: FitnessVector<Goal>,
}

#[derive(Serialize)]
pub(super) struct TargetSelection<'a> {
    target: &'a str,
    fronts: Vec<Vec<u64>>,
    parents: Vec<u64>,
}

#[derive(Default)]
pub(super) struct Selection {
    members: BTreeMap<String, Vec<Member>>,
    covered: BTreeSet<Goal>,
}

impl Selection {
    pub(super) fn parent(&self, target: &str, visit: usize) -> Option<u64> {
        let pool = self.members.get(target).filter(|pool| !pool.is_empty())?;
        Some(pool[visit % pool.len()].id)
    }

    pub(super) fn update<'a>(
        &mut self,
        targets: &'a [Callable],
        function_ids: &BTreeMap<&str, u64>,
        candidates: &[Candidate],
        programs: &[SavedProgram],
        evaluation: &BatchEvaluation,
        active: Option<&BTreeSet<BranchGoalId>>,
    ) -> Vec<TargetSelection<'a>> {
        for ((candidate, program), result) in candidates.iter().zip(programs).zip(&evaluation.cases)
        {
            if result.outcome != CaseOutcome::Passed {
                continue;
            }
            let mut fitness: FitnessVector<Goal> = result
                .branch_scores()
                .map(|(goal, score)| (Goal::Branch(goal), score))
                .collect();
            if active.is_none() {
                fitness.extend(
                    result
                        .match_arm_distances()
                        .map(|(goal, distance)| (Goal::MatchArm(goal), (0, distance))),
                );
            }
            self.covered.extend(
                fitness
                    .iter()
                    .filter_map(|(&goal, &score)| (score == (0, 0)).then_some(goal)),
            );
            self.members
                .entry(candidate.function.clone())
                .or_default()
                .push(Member {
                    id: result.id,
                    statements: program.program.statements.len(),
                    fitness,
                });
        }
        let mut goals_by_id: BTreeMap<u64, Vec<Goal>> = BTreeMap::new();
        for &goal in &evaluation.branch_goals {
            let objective = Goal::Branch(goal);
            if active.map_or_else(
                || !self.covered.contains(&objective),
                |active| active.contains(&goal),
            ) {
                goals_by_id
                    .entry(goal.function_id)
                    .or_default()
                    .push(objective);
            }
        }
        if active.is_none() {
            for &goal in &evaluation.match_arm_goals {
                let objective = Goal::MatchArm(goal);
                if !self.covered.contains(&objective) {
                    goals_by_id
                        .entry(goal.function_id)
                        .or_default()
                        .push(objective);
                }
            }
        }
        targets
            .iter()
            .filter_map(|target| {
                let members = self.members.get_mut(&target.name)?;
                let goals = target
                    .expected_calls()
                    .iter()
                    .filter_map(|name| function_ids.get(name.as_str()))
                    .filter_map(|id| goals_by_id.get(id))
                    .flatten()
                    .copied()
                    .collect();
                let individuals: Vec<_> = members
                    .iter()
                    .map(|member| Individual {
                        id: member.id,
                        statements: member.statements,
                        fitness: &member.fitness,
                    })
                    .collect();
                let mut fronts = preference_fronts(&individuals, &goals);
                if active.is_some() {
                    sort_by_subvector_dominance(&mut fronts, &individuals, &goals);
                }
                let parents: Vec<_> = fronts
                    .iter()
                    .flatten()
                    .copied()
                    .take(PARENT_LIMIT)
                    .collect();
                let mut by_id: BTreeMap<_, _> = members
                    .drain(..)
                    .map(|member| (member.id, member))
                    .collect();
                members.extend(parents.iter().filter_map(|id| by_id.remove(id)));
                Some(TargetSelection {
                    target: &target.name,
                    fronts,
                    parents,
                })
            })
            .collect()
    }
}

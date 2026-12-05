use std::collections::{BTreeMap, BTreeSet};

use rusty_unit_core::feedback::GoalId;
use rusty_unit_core::selection::{
    FitnessVector, Individual, preference_fronts, sort_by_subvector_dominance,
};
use serde::Serialize;

use crate::evaluation::{BatchEvaluation, CaseOutcome};
use crate::{Callable, Candidate, SavedProgram};

const PARENT_LIMIT: usize = 4;

struct Member {
    id: u64,
    statements: usize,
    fitness: FitnessVector<GoalId>,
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
    covered: BTreeSet<GoalId>,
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
        active: Option<&BTreeSet<GoalId>>,
    ) -> Vec<TargetSelection<'a>> {
        for ((candidate, program), result) in candidates.iter().zip(programs).zip(&evaluation.cases)
        {
            if result.outcome != CaseOutcome::Passed {
                continue;
            }
            self.covered.extend(result.covered_goals());
            // These inputs are paired with user-supplied results, not mutation parents.
            if candidate.has_enum_expectation() {
                continue;
            }
            self.members
                .entry(candidate.function.clone())
                .or_default()
                .push(Member {
                    id: result.id,
                    statements: program.program.statements.len(),
                    fitness: result.scores().collect(),
                });
        }
        let goals = evaluation.goals().filter(|goal| {
            active.map_or_else(
                || !self.covered.contains(goal),
                |active| active.contains(goal),
            )
        });
        let mut goals_by_id: BTreeMap<u64, Vec<GoalId>> = BTreeMap::new();
        for goal in goals {
            goals_by_id
                .entry(goal.function_id())
                .or_default()
                .push(goal);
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

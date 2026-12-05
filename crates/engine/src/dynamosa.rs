use std::collections::{BTreeMap, BTreeSet};

use rusty_unit_core::feedback::{GoalId, coverage_goal_dependencies};
use rusty_unit_core::mir_model::Analysis;
use serde::Serialize;
use serde_json::{Value, json};

use crate::SavedProgram;
use crate::evaluation::{BatchEvaluation, CaseOutcome};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
struct Representative {
    statements: usize,
    candidate_id: u64,
}

pub(super) struct DynamicSearch {
    prerequisites: BTreeMap<GoalId, Option<GoalId>>,
    dependents: BTreeMap<GoalId, Vec<GoalId>>,
    active: BTreeSet<GoalId>,
    archive: BTreeMap<GoalId, Representative>,
}

impl DynamicSearch {
    pub(super) fn new(mir: &Analysis, selected: &BTreeSet<&str>) -> Self {
        let prerequisites = mir
            .functions
            .iter()
            .filter(|body| selected.contains(body.name.as_str()))
            .flat_map(coverage_goal_dependencies)
            .collect::<BTreeMap<_, _>>();
        let mut active = BTreeSet::new();
        let mut dependents: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for (&goal, &prerequisite) in &prerequisites {
            if let Some(parent) = prerequisite {
                dependents.entry(parent).or_default().push(goal);
            } else {
                active.insert(goal);
            }
        }
        Self {
            prerequisites,
            dependents,
            active,
            archive: BTreeMap::new(),
        }
    }

    pub(super) fn active(&self) -> &BTreeSet<GoalId> {
        &self.active
    }

    pub(super) fn update(&mut self, programs: &[SavedProgram], report: &BatchEvaluation) {
        for (program, case) in programs.iter().zip(&report.cases) {
            if case.outcome != CaseOutcome::Passed {
                continue;
            }
            let proposed = Representative {
                statements: program.program.statements.len(),
                candidate_id: case.id,
            };
            for goal in case
                .covered_goals()
                .filter(|goal| self.prerequisites.contains_key(goal))
            {
                self.archive
                    .entry(goal)
                    .and_modify(|previous| *previous = (*previous).min(proposed))
                    .or_insert(proposed);
            }
        }
        let mut satisfied: Vec<_> = self
            .active
            .iter()
            .copied()
            .filter(|goal| self.archive.contains_key(goal))
            .collect();
        while let Some(goal) = satisfied.pop() {
            self.active.remove(&goal);
            for &child in self.dependents.get(&goal).into_iter().flatten() {
                if self.archive.contains_key(&child) {
                    // This goal was reached in the same or an earlier batch.
                    satisfied.push(child);
                } else {
                    self.active.insert(child);
                }
            }
        }
    }

    pub(super) fn representatives(&self) -> BTreeSet<u64> {
        self.archive
            .values()
            .map(|entry| entry.candidate_id)
            .collect()
    }

    pub(super) fn report(&self, evaluation: &BatchEvaluation) -> Value {
        let goals: Vec<_> = self.prerequisites.iter().map(|(goal, prerequisite)| {
            json!({"goal": goal, "prerequisite": prerequisite, "representative": self.archive.get(goal)})
        }).collect();
        let unsupported: Vec<_> = evaluation
            .goals()
            .filter(|goal| !self.prerequisites.contains_key(goal))
            .collect();
        json!({
            "schema_version": goal_schema_version(evaluation),
            "goals": goals,
            "active": self.active,
            "unsupported_goals": unsupported,
        })
    }
}

pub(super) fn goal_schema_version(evaluation: &BatchEvaluation) -> u32 {
    if evaluation.match_arm_goals.is_empty() {
        1
    } else {
        2
    }
}

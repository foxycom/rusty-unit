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

#[cfg(test)]
mod tests {
    use rusty_unit_core::feedback::BranchGoalId;
    use rusty_unit_core::graph::control_dependence;
    use rusty_unit_core::mir_model::{Analysis, Branch, Function};
    use rusty_unit_core::test_case::{Literal, Statement, TestCase, ValueId};

    use super::*;

    fn program(id: u64, statements: usize) -> SavedProgram {
        SavedProgram {
            id,
            program: TestCase {
                schema_version: 1,
                statements: (0..statements)
                    .map(|index| Statement::Literal {
                        result: ValueId(index as u32),
                        value: Literal::I32(0),
                    })
                    .collect(),
            },
        }
    }

    #[test]
    fn archive_retains_shortest_then_earliest_representative_across_goals() {
        let mir = Analysis {
            schema_version: 1,
            name: "demo".into(),
            compiler: "test".into(),
            mir_stage: "built".into(),
            functions: vec![Function {
                name: "target".into(),
                global_id: "target".into(),
                trace_id: 1,
                src_file_path: "src/lib.rs".into(),
                entry: 0,
                blocks: Vec::new(),
                edges: Vec::new(),
                control_dependence: control_dependence(&[vec![1, 2], vec![], vec![]], 0),
                branches: vec![Branch {
                    block: 0,
                    true_target: 1,
                    false_target: 2,
                    strategy: "int_comparison".into(),
                    operator: Some("eq".into()),
                    negated: false,
                }],
                match_arms: Vec::new(),
            }],
            comparison_constants: BTreeMap::new(),
            string_targets: BTreeSet::new(),
            result_string_targets: BTreeSet::new(),
            duration_result_string_targets: BTreeSet::new(),
            cow_str_result_string_targets: BTreeSet::new(),
            cow_str_string_targets: BTreeSet::new(),
            enum_targets: Default::default(),
            enum_method_targets: Default::default(),
            repeated_move_targets: Default::default(),
        };
        let selected = BTreeSet::from(["target"]);
        let mut archive = DynamicSearch::new(&mir, &selected);
        let goal_true = BranchGoalId {
            function_id: 1,
            source_block: 0,
            outcome: true,
        };
        let goal_false = BranchGoalId {
            function_id: 1,
            source_block: 0,
            outcome: false,
        };

        // Initial batch: candidate 1 (len 3) covers false, candidate 2 (len 5) covers true,
        // candidate 3 (len 1) fails and must never enter the archive.
        archive.update(
            &[program(1, 3), program(2, 5), program(3, 1)],
            &BatchEvaluation::for_test(vec![
                (1, CaseOutcome::Passed, vec![goal_false]),
                (2, CaseOutcome::Passed, vec![goal_true]),
                (3, CaseOutcome::Failed, vec![goal_true, goal_false]),
            ]),
        );
        assert_eq!(archive.representatives(), BTreeSet::from([1, 2]));

        // Second batch: candidate 4 (len 2) replaces candidate 2 for goal_true;
        // candidate 5 (len 3) ties candidate 1 on length for goal_false, so candidate 1 wins.
        archive.update(
            &[program(4, 2), program(5, 3)],
            &BatchEvaluation::for_test(vec![
                (4, CaseOutcome::Passed, vec![goal_true]),
                (5, CaseOutcome::Passed, vec![goal_false]),
            ]),
        );
        assert_eq!(archive.representatives(), BTreeSet::from([1, 4]));
    }
}

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::Path;
use std::process::ExitStatus;

use rusty_unit_core::feedback::{
    BranchGoal, BranchGoalId, Fitness, GoalId, MatchArmGoalId, TestFeedback, branch_fitness,
    parse_trace,
};
use rusty_unit_core::mir_model::{Analysis, Function};
use serde::Serialize;
use serde_json::Value;

use crate::{Candidate, Result, StageError};

#[derive(Serialize)]
pub(super) struct FunctionCoverage {
    covered_blocks: usize,
    total_blocks: usize,
}

pub(super) fn coverage_by_function<'a>(
    mir: &'a Analysis,
    selected: &BTreeSet<&str>,
    covered: &BTreeSet<(u64, usize)>,
) -> BTreeMap<&'a str, FunctionCoverage> {
    mir.functions
        .iter()
        .filter(|body| selected.contains(body.name.as_str()))
        .map(|body| {
            let reachable = &body.control_dependence.reachable_blocks;
            let coverage = FunctionCoverage {
                covered_blocks: reachable
                    .iter()
                    .filter(|&&block| covered.contains(&(body.trace_id, block)))
                    .count(),
                total_blocks: reachable.len(),
            };
            (body.name.as_str(), coverage)
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum CaseOutcome {
    Passed,
    Failed,
    TimedOut,
    NotRun,
    Unknown,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum BatchStatus {
    Complete,
    CompilationFailed,
    TimedOut,
    ExecutionFailed,
    IncompleteFeedback,
}

#[derive(Serialize)]
struct BranchEvaluation {
    #[serde(flatten)]
    goal: BranchGoalId,
    #[serde(flatten)]
    fitness: Fitness,
}

#[derive(Serialize)]
struct MatchArmEvaluation {
    #[serde(flatten)]
    goal: MatchArmGoalId,
    #[serde(flatten)]
    fitness: Fitness,
}

#[derive(Serialize)]
pub(super) struct CaseEvaluation {
    pub(super) id: u64,
    pub(super) outcome: CaseOutcome,
    pub(super) covered_blocks: Vec<(u64, usize)>,
    branch_fitness: Vec<BranchEvaluation>,
    match_arm_fitness: Vec<MatchArmEvaluation>,
}

impl CaseEvaluation {
    pub(super) fn covered_goals(&self) -> impl Iterator<Item = GoalId> + '_ {
        self.scores()
            .filter_map(|(goal, score)| (score == (0, 0)).then_some(goal))
    }

    pub(super) fn scores(&self) -> impl Iterator<Item = (GoalId, (usize, u64))> + '_ {
        self.branch_fitness
            .iter()
            .map(|entry| (GoalId::Branch(entry.goal), &entry.fitness))
            .chain(
                self.match_arm_fitness
                    .iter()
                    .map(|entry| (GoalId::MatchArm(entry.goal), &entry.fitness)),
            )
            .map(|(goal, fitness)| (goal, (fitness.approach_level, fitness.branch_distance)))
    }
}

#[derive(Serialize)]
pub(super) struct BatchEvaluation {
    schema_version: u32,
    status: BatchStatus,
    pub(super) error: Option<String>,
    pub(super) total_blocks: usize,
    pub(super) branch_goals: Vec<BranchGoalId>,
    pub(super) match_arm_goals: BTreeSet<MatchArmGoalId>,
    pub(super) cases: Vec<CaseEvaluation>,
}

impl BatchEvaluation {
    pub(super) fn goals(&self) -> impl Iterator<Item = GoalId> + '_ {
        self.branch_goals
            .iter()
            .copied()
            .map(GoalId::Branch)
            .chain(self.match_arm_goals.iter().copied().map(GoalId::MatchArm))
    }

    pub(super) fn write(&self, output: &Path) -> Result<()> {
        let file = File::create(output.join("evaluations.json")).map_err(|e| e.to_string())?;
        let mut writer = BufWriter::new(file);
        serde_json::to_writer_pretty(&mut writer, self).map_err(|e| e.to_string())?;
        writer.flush().map_err(|e| e.to_string())
    }

    fn fail(&mut self, status: BatchStatus, error: impl Into<String>) {
        self.status = status;
        self.error = Some(error.into());
    }
}

#[derive(Default)]
struct Events {
    started: BTreeSet<u64>,
    finished: BTreeMap<u64, CaseOutcome>,
    compiler_error: bool,
    duplicate_result: bool,
}

impl Events {
    fn parse(log: &str) -> Self {
        let mut events = Self::default();
        for line in log.lines() {
            let Ok(value) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            if value["reason"] == "compiler-message" && value["message"]["level"] == "error" {
                events.compiler_error = true;
            }
            if value["type"] != "test" {
                continue;
            }
            let Some(id) = value["name"]
                .as_str()
                .and_then(|name| name.rsplit_once("rusty_tests::case_"))
                .filter(|(prefix, _)| prefix.is_empty() || prefix.ends_with("::"))
                .and_then(|(_, id)| id.parse().ok())
            else {
                continue;
            };
            let outcome = match value["event"].as_str() {
                Some("started") => {
                    events.started.insert(id);
                    continue;
                }
                Some("ok") => CaseOutcome::Passed,
                Some("failed") => CaseOutcome::Failed,
                _ => continue,
            };
            if events.finished.insert(id, outcome).is_some() {
                events.finished.insert(id, CaseOutcome::Unknown);
                events.duplicate_result = true;
            }
        }
        events
    }
}

struct Objectives<'a> {
    by_id: BTreeMap<u64, &'a Function>,
    by_name: BTreeMap<&'a str, &'a Function>,
    blocks: BTreeSet<(u64, usize)>,
    goals: BTreeMap<u64, Vec<BranchGoalId>>,
    match_arm_goals: BTreeSet<MatchArmGoalId>,
    generic_ids: &'a BTreeSet<u64>,
}

impl<'a> Objectives<'a> {
    fn new(mir: &'a Analysis, selected: &BTreeSet<&str>, generic_ids: &'a BTreeSet<u64>) -> Self {
        let mut blocks = BTreeSet::new();
        let mut goals = BTreeMap::new();
        let mut match_arm_goals = BTreeSet::new();
        for function in mir
            .functions
            .iter()
            .filter(|f| selected.contains(f.name.as_str()))
        {
            let id = function.trace_id;
            let reachable = &function.control_dependence.reachable_blocks;
            blocks.extend(reachable.iter().map(|&block| (id, block)));
            let local = function
                .branches
                .iter()
                .filter(|branch| blocks.contains(&(id, branch.block)))
                .flat_map(|branch| {
                    [false, true].map(|outcome| BranchGoalId {
                        function_id: id,
                        source_block: branch.block,
                        outcome,
                    })
                })
                .collect::<Vec<_>>();
            if !local.is_empty() {
                goals.insert(id, local);
            }
            match_arm_goals.extend(
                function
                    .match_arms
                    .iter()
                    .filter(|arm| blocks.contains(&(id, arm.block)))
                    .map(|arm| MatchArmGoalId {
                        function_id: id,
                        source_block: arm.block,
                        target_block: arm.target,
                    }),
            );
        }
        Self {
            by_id: mir.functions.iter().map(|f| (f.trace_id, f)).collect(),
            by_name: mir.functions.iter().map(|f| (f.name.as_str(), f)).collect(),
            blocks,
            goals,
            match_arm_goals,
            generic_ids,
        }
    }

    fn measure(
        &self,
        candidate: &Candidate,
        test: &TestFeedback,
        case: &mut CaseEvaluation,
    ) -> Result<()> {
        let mut direct_generic_ids = BTreeSet::new();
        for name in candidate.expected_calls() {
            let body = self
                .by_name
                .get(name.as_str())
                .ok_or("missing callable in analysis")?;
            if !test
                .visited
                .get(&body.trace_id)
                .is_some_and(|visited| visited.contains(&body.entry))
            {
                return Err(format!(
                    "test {} did not enter instrumented function {name}",
                    candidate.id
                ));
            }
            if self.generic_ids.contains(&body.trace_id) {
                direct_generic_ids.insert(body.trace_id);
            }
        }
        for (&id, visited) in &test.visited {
            let Some(body) = self.by_id.get(&id) else {
                continue;
            };
            if visited.iter().any(|block| *block >= body.blocks.len()) {
                return Err("trace block identities do not match the analysis".into());
            }
            // A trace identifies a generic definition, not an instantiation.
            if self.generic_ids.contains(&id) && !direct_generic_ids.contains(&id) {
                continue;
            }
            case.covered_blocks.extend(
                visited
                    .iter()
                    .map(|&block| (id, block))
                    .filter(|goal| self.blocks.contains(goal)),
            );
            for &goal in self.goals.get(&id).into_iter().flatten() {
                let branch = BranchGoal {
                    source: goal.source_block,
                    outcome: goal.outcome,
                };
                if let Some(fitness) = branch_fitness(body, branch, test) {
                    case.branch_fitness.push(BranchEvaluation { goal, fitness });
                }
            }
        }
        case.match_arm_fitness = self.measure_match_arms(test, &direct_generic_ids)?;
        Ok(())
    }

    fn measure_match_arms(
        &self,
        test: &TestFeedback,
        direct_generic_ids: &BTreeSet<u64>,
    ) -> Result<Vec<MatchArmEvaluation>> {
        let mut best = BTreeMap::<MatchArmGoalId, u64>::new();
        for (&(id, source), observations) in &test.match_arms {
            let Some(body) = self.by_id.get(&id) else {
                continue;
            };
            if !self.blocks.contains(&(id, body.entry))
                || (self.generic_ids.contains(&id) && !direct_generic_ids.contains(&id))
            {
                continue;
            }
            let visited = test
                .visited
                .get(&id)
                .filter(|visited| visited.contains(&source))
                .ok_or("integer switch feedback has no matching block visit")?;
            for observation in observations {
                let goal = MatchArmGoalId {
                    function_id: id,
                    source_block: source,
                    target_block: observation.target,
                };
                if !self.match_arm_goals.contains(&goal)
                    || (observation.distance == 0 && !visited.contains(&observation.target))
                {
                    return Err("integer switch feedback does not match the MIR analysis".into());
                }
                best.entry(goal)
                    .and_modify(|distance| *distance = (*distance).min(observation.distance))
                    .or_insert(observation.distance);
            }
        }
        Ok(best
            .into_iter()
            .map(|(goal, distance)| MatchArmEvaluation {
                goal,
                fitness: Fitness::direct(distance, true),
            })
            .collect())
    }
}

pub(super) fn evaluate(
    output: &Path,
    candidates: &[Candidate],
    mir: &Analysis,
    selected: &BTreeSet<&str>,
    generic_ids: &BTreeSet<u64>,
    execution: std::result::Result<ExitStatus, StageError>,
) -> BatchEvaluation {
    let objectives = Objectives::new(mir, selected, generic_ids);
    let log = fs::read_to_string(output.join("execution.stdout"));
    let events = log
        .as_ref()
        .map_or_else(|_| Events::default(), |log| Events::parse(log));
    let has_failed_tests = events
        .finished
        .values()
        .any(|outcome| *outcome == CaseOutcome::Failed);
    let mut report = BatchEvaluation {
        schema_version: 1,
        status: BatchStatus::Complete,
        error: None,
        total_blocks: objectives.blocks.len(),
        branch_goals: objectives.goals.values().flatten().copied().collect(),
        match_arm_goals: objectives.match_arm_goals.clone(),
        cases: candidates
            .iter()
            .map(|candidate| CaseEvaluation {
                id: candidate.id,
                outcome: events
                    .finished
                    .get(&candidate.id)
                    .copied()
                    .unwrap_or(CaseOutcome::Unknown),
                covered_blocks: Vec::new(),
                branch_fitness: Vec::new(),
                match_arm_fitness: Vec::new(),
            })
            .collect(),
    };
    match execution {
        Err(StageError::Timeout(error)) => {
            for case in &mut report.cases {
                if events.started.contains(&case.id) && !events.finished.contains_key(&case.id) {
                    case.outcome = CaseOutcome::TimedOut;
                }
            }
            report.fail(BatchStatus::TimedOut, error);
        }
        Err(StageError::Io(error)) => report.fail(BatchStatus::ExecutionFailed, error),
        Ok(status)
            if !status.success()
                && events.compiler_error
                && events.started.is_empty()
                && events.finished.is_empty() =>
        {
            for case in &mut report.cases {
                case.outcome = CaseOutcome::NotRun;
            }
            report.fail(
                BatchStatus::CompilationFailed,
                "instrumented test compilation failed; inspect execution.stdout and execution.stderr",
            );
        }
        Ok(status)
            if events.duplicate_result
                || !events
                    .finished
                    .keys()
                    .copied()
                    .eq(candidates.iter().map(|case| case.id))
                || status.success() == has_failed_tests =>
        {
            report.fail(
                BatchStatus::IncompleteFeedback,
                "execution failed or test feedback is incomplete; inspect execution logs",
            );
        }
        Ok(_) => {
            if let Err(error) = collect_feedback(output, candidates, &objectives, &mut report.cases)
            {
                // Partial or inconsistent traces must not become selection data.
                for case in &mut report.cases {
                    case.covered_blocks.clear();
                    case.branch_fitness.clear();
                    case.match_arm_fitness.clear();
                }
                report.fail(BatchStatus::IncompleteFeedback, error);
            }
        }
    }
    report
}

fn collect_feedback(
    output: &Path,
    candidates: &[Candidate],
    objectives: &Objectives<'_>,
    cases: &mut [CaseEvaluation],
) -> Result<()> {
    let diagnostics =
        fs::read_to_string(output.join("execution.stderr")).map_err(|e| e.to_string())?;
    if diagnostics.contains("rusty_monitor: cannot") {
        return Err(
            "runtime monitor reported incomplete feedback; inspect execution.stderr".into(),
        );
    }
    let trace = fs::read_to_string(output.join("traces.txt"))
        .map_err(|e| format!("trace feedback missing: {e}"))?;
    let feedback = parse_trace(&trace)?;
    for (candidate, case) in candidates.iter().zip(cases) {
        if case.outcome == CaseOutcome::Passed {
            let test = feedback
                .get(&case.id)
                .ok_or("passing test has no execution feedback")?;
            objectives.measure(candidate, test, case)?;
        }
    }
    Ok(())
}

#[cfg(test)]
impl BatchEvaluation {
    pub(super) fn for_test(cases: Vec<(u64, CaseOutcome, Vec<BranchGoalId>)>) -> Self {
        let cases = cases
            .into_iter()
            .map(|(id, outcome, covered)| CaseEvaluation {
                id,
                outcome,
                covered_blocks: Vec::new(),
                branch_fitness: covered
                    .into_iter()
                    .map(|goal| BranchEvaluation {
                        goal,
                        fitness: Fitness::direct(0, true),
                    })
                    .collect(),
                match_arm_fitness: Vec::new(),
            })
            .collect();
        Self {
            schema_version: 1,
            status: BatchStatus::Complete,
            error: None,
            total_blocks: 0,
            branch_goals: Vec::new(),
            match_arm_goals: BTreeSet::new(),
            cases,
        }
    }
}

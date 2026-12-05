//! Validated runtime feedback and conservative branch-goal fitness.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::distance::{Distances, MAX_DISTANCE};
use crate::mir_model::{Branch, Function};

#[derive(Debug)]
pub struct Observation {
    pub true_target: usize,
    pub false_target: usize,
    pub distances: Distances,
}

#[derive(Debug, Default)]
pub struct TestFeedback {
    pub visited: BTreeMap<u64, BTreeSet<usize>>,
    pub branches: BTreeMap<(u64, usize), Vec<Observation>>,
    pub match_arms: BTreeMap<(u64, usize), Vec<MatchObservation>>,
}

/// Distance to one explicit arm when its switch was evaluated, whether taken or not.
#[derive(Debug)]
pub struct MatchObservation {
    pub target: usize,
    pub distance: u64,
}

/// Existing numeric block lines remain valid. New branch lines are:
/// `branch test function source true_target false_target d_true d_false precise`.
/// Integer switch lines are `match test function source target distance`.
pub fn parse_trace(text: &str) -> Result<BTreeMap<u64, TestFeedback>, String> {
    let mut tests: BTreeMap<u64, TestFeedback> = BTreeMap::new();
    for (row, line) in text.lines().enumerate() {
        let fields: Vec<_> = line.split_whitespace().collect();
        let bad = || format!("invalid trace record at line {}", row + 1);
        if fields.is_empty() {
            continue;
        }
        let number = |index: usize| fields[index].parse::<u64>().map_err(|_| bad());
        let index = |value: u64| usize::try_from(value).map_err(|_| bad());
        if fields.len() == 3 {
            let (test, function, block) = (number(0)?, number(1)?, index(number(2)?)?);
            tests
                .entry(test)
                .or_default()
                .visited
                .entry(function)
                .or_default()
                .insert(block);
        } else if fields.len() == 9 && fields[0] == "branch" {
            let (test, function, source) = (number(1)?, number(2)?, index(number(3)?)?);
            let (true_target, false_target) = (index(number(4)?)?, index(number(5)?)?);
            let (when_true, when_false, precise) = (number(6)?, number(7)?, number(8)?);
            if true_target == false_target
                || precise > 1
                || (when_true == 0) == (when_false == 0)
                || when_true.max(when_false) > if precise == 1 { MAX_DISTANCE } else { 1 }
            {
                return Err(bad());
            }
            tests
                .entry(test)
                .or_default()
                .branches
                .entry((function, source))
                .or_default()
                .push(Observation {
                    true_target,
                    false_target,
                    distances: Distances {
                        when_true,
                        when_false,
                        precise: precise == 1,
                    },
                });
        } else if fields.len() == 6 && fields[0] == "match" {
            let (test, function, source) = (number(1)?, number(2)?, index(number(3)?)?);
            let (target, distance) = (index(number(4)?)?, number(5)?);
            // The largest possible difference between two i32 values fits in u32.
            if distance > u64::from(u32::MAX) {
                return Err(bad());
            }
            tests
                .entry(test)
                .or_default()
                .match_arms
                .entry((function, source))
                .or_default()
                .push(MatchObservation { target, distance });
        } else {
            return Err(bad());
        }
    }
    Ok(tests)
}

#[derive(Clone, Copy, Debug)]
pub struct BranchGoal {
    pub source: usize,
    pub outcome: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct BranchGoalId {
    pub function_id: u64,
    pub source_block: usize,
    pub outcome: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct MatchArmGoalId {
    pub function_id: u64,
    pub source_block: usize,
    pub target_block: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(untagged)]
pub enum GoalId {
    Branch(BranchGoalId),
    MatchArm(MatchArmGoalId),
}

impl GoalId {
    pub fn function_id(self) -> u64 {
        match self {
            Self::Branch(goal) => goal.function_id,
            Self::MatchArm(goal) => goal.function_id,
        }
    }

    fn branch(self) -> Option<BranchGoalId> {
        match self {
            Self::Branch(goal) => Some(goal),
            Self::MatchArm(_) => None,
        }
    }
}

/// Return the reachable Boolean goals with an unambiguous acyclic prerequisite
/// chain. A root has no prerequisite; both outcomes of a controlled branch share
/// the same prerequisite outcome.
pub fn branch_goal_dependencies(
    function: &Function,
) -> BTreeMap<BranchGoalId, Option<BranchGoalId>> {
    goal_dependencies(function, false)
        .into_iter()
        .filter_map(|(goal, parent)| Some((goal.branch()?, parent.and_then(GoalId::branch))))
        .collect()
}

/// Return reachable Boolean and explicit integer-arm goals whose prerequisites
/// form unambiguous acyclic chains of measured outcomes.
pub fn coverage_goal_dependencies(function: &Function) -> BTreeMap<GoalId, Option<GoalId>> {
    goal_dependencies(function, true)
}

fn goal_dependencies(function: &Function, include_match: bool) -> BTreeMap<GoalId, Option<GoalId>> {
    let reachable: BTreeSet<_> = function
        .control_dependence
        .reachable_blocks
        .iter()
        .copied()
        .collect();
    let mut exits: BTreeMap<usize, Vec<(usize, GoalId)>> = BTreeMap::new();
    for branch in function
        .branches
        .iter()
        .filter(|branch| reachable.contains(&branch.block))
    {
        exits.entry(branch.block).or_default().extend(
            [(false, branch.false_target), (true, branch.true_target)].map(|(outcome, target)| {
                (
                    target,
                    GoalId::Branch(BranchGoalId {
                        function_id: function.trace_id,
                        source_block: branch.block,
                        outcome,
                    }),
                )
            }),
        );
    }
    if include_match {
        for arm in function
            .match_arms
            .iter()
            .filter(|arm| reachable.contains(&arm.block))
        {
            exits.entry(arm.block).or_default().push((
                arm.target,
                GoalId::MatchArm(MatchArmGoalId {
                    function_id: function.trace_id,
                    source_block: arm.block,
                    target_block: arm.target,
                }),
            ));
        }
    }
    let mut pending = Vec::new();
    let mut children: BTreeMap<GoalId, Vec<GoalId>> = BTreeMap::new();
    for (&source, outcomes) in &exits {
        match control_edge(function, source) {
            Some(None) => pending.extend(outcomes.iter().map(|&(_, goal)| (goal, None))),
            Some(Some((controller, successor))) => {
                let Some(controller_exits) = exits.get(&controller) else {
                    continue;
                };
                let mut parents = controller_exits
                    .iter()
                    .filter(|&&(target, _)| target == successor);
                if let (Some(&(_, parent)), None) = (parents.next(), parents.next()) {
                    children
                        .entry(parent)
                        .or_default()
                        .extend(outcomes.iter().map(|&(_, goal)| goal));
                }
            }
            None => {}
        }
    }
    let mut goals = BTreeMap::new();
    while let Some((goal, prerequisite)) = pending.pop() {
        goals.insert(goal, prerequisite);
        // A chain with a cycle or unsupported ancestor cannot be reached from a root.
        if let Some(children) = children.remove(&goal) {
            pending.extend(children.into_iter().map(|child| (child, Some(goal))));
        }
    }
    goals
}

fn control_edge(function: &Function, source: usize) -> Option<Option<(usize, usize)>> {
    if function.control_dependence.status != "complete" {
        return None;
    }
    let requirements: BTreeSet<_> = function
        .control_dependence
        .requirements
        .iter()
        .filter(|edge| edge.dependent == source)
        .map(|edge| (edge.controller, edge.successor))
        .collect();
    let mut requirements = requirements.into_iter();
    let Some((controller, successor)) = requirements.next() else {
        // Older reports may contain an unlabeled CDG edge without its outcome.
        return (!function
            .control_dependence
            .edges
            .iter()
            .any(|edge| edge.dependent == source))
        .then_some(None);
    };
    if controller == source || requirements.next().is_some() {
        return None;
    }
    Some(Some((controller, successor)))
}

fn control_prerequisite(function: &Function, source: usize) -> Option<Option<BranchGoal>> {
    let Some((controller, successor)) = control_edge(function, source)? else {
        return Some(None);
    };
    let branch = function
        .branches
        .iter()
        .find(|branch| branch.block == controller)?;
    if branch.true_target == branch.false_target {
        return None;
    }
    let outcome = if successor == branch.true_target {
        true
    } else if successor == branch.false_target {
        false
    } else {
        return None;
    };
    Some(Some(BranchGoal {
        source: controller,
        outcome,
    }))
}

#[derive(Debug, Serialize)]
pub struct Fitness {
    pub approach_level: usize,
    pub branch_distance: u64,
    pub precise: bool,
    pub score: f64,
}

impl Fitness {
    /// Fitness for a goal whose predicate or switch was actually evaluated.
    pub fn direct(branch_distance: u64, precise: bool) -> Self {
        Self::new(0, branch_distance, precise)
    }

    fn new(approach_level: usize, branch_distance: u64, precise: bool) -> Self {
        let distance = branch_distance as f64;
        Self {
            approach_level,
            branch_distance,
            precise,
            score: approach_level as f64 + distance / (distance + 1.0),
        }
    }
}

/// Exact local distances when the branch was evaluated. Otherwise, follow an
/// unambiguous acyclic chain of labeled control prerequisites to an evaluated
/// ancestor. Unsupported/ambiguous graphs or missing feedback return None.
pub fn branch_fitness(
    function: &Function,
    goal: BranchGoal,
    feedback: &TestFeedback,
) -> Option<Fitness> {
    let branch = function
        .branches
        .iter()
        .find(|branch| branch.block == goal.source)?;
    if let Some((distance, precise)) = observed(function.trace_id, branch, goal.outcome, feedback)?
    {
        return Some(Fitness::direct(distance, precise));
    }
    let mut current = goal.source;
    let mut seen = BTreeSet::new();
    let mut level = 0;
    while seen.insert(current) {
        let BranchGoal {
            source: controller,
            outcome,
        } = control_prerequisite(function, current)??;
        let branch = function
            .branches
            .iter()
            .find(|branch| branch.block == controller)?;
        level += 1;
        if let Some((distance, precise)) = observed(function.trace_id, branch, outcome, feedback)? {
            // A supposedly satisfied prerequisite without the required predicate
            // being observed can indicate panic, configuration mismatch, or lost
            // feedback. Do not invent a finite directional estimate in that case.
            if distance == 0 {
                return None;
            }
            return Some(Fitness::new(level, distance, precise));
        }
        current = controller;
    }
    None
}

fn observed(
    function: u64,
    branch: &Branch,
    outcome: bool,
    feedback: &TestFeedback,
) -> Option<Option<(u64, bool)>> {
    let Some(events) = feedback.branches.get(&(function, branch.block)) else {
        return Some(None);
    };
    if events.is_empty() || !feedback.visited.get(&function)?.contains(&branch.block) {
        return None;
    }
    let mut best = None;
    for event in events {
        if event.true_target != branch.true_target || event.false_target != branch.false_target {
            return None;
        }
        let distance = if outcome {
            event.distances.when_true
        } else {
            event.distances.when_false
        };
        let candidate = (distance, !event.distances.precise);
        best = Some(best.map_or(candidate, |old| std::cmp::min(old, candidate)));
    }
    Some(best.map(|(distance, imprecise)| (distance, !imprecise)))
}

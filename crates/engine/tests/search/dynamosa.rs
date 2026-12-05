use super::*;
use rusty_unit_engine::{Algorithm, search_with_algorithm};
use serde_json::{Value, json};
use std::path::Path;

fn json_file(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

#[test]
fn dynamosa_unlocks_nested_goals_and_replays_their_archive_representative() {
    let source = include_str!("../../examples/fixed-target-selection/src/lib.rs");
    let fixture = Fixture::new(source);
    let run = |name, algorithm| {
        let mut config = fixture.config(name);
        config.samples = 32;
        search_with_algorithm(config, algorithm).unwrap()
    };
    let baseline = run("seeded", Algorithm::ConstantSeeding);
    let guided = run("dynamic", Algorithm::DynaMosa);
    let repeat = run("repeat", Algorithm::DynaMosa);
    assert_eq!(guided.candidates.len(), baseline.candidates.len());
    assert_eq!(guided.passed, 32);
    assert_eq!(guided.failed, 0);
    assert_eq!(guided.candidates[..8], baseline.candidates[..8]);
    assert_eq!(guided.total_blocks, baseline.total_blocks);
    assert!(guided.covered_blocks > baseline.covered_blocks);
    assert_eq!(guided.candidates, repeat.candidates);
    assert_eq!(guided.archive, repeat.archive);
    let output = fixture.0.join("dynamic");
    let selection = json_file(&output.join("generations/1/selection.json"));
    let archive = json_file(&output.join("branch-archive.json"));
    assert_eq!(archive["schema_version"], 1);
    assert_eq!(selection["schema_version"], 1);
    assert_eq!(
        archive,
        json_file(&fixture.0.join("repeat/branch-archive.json"))
    );
    assert_eq!(archive["active"], json!([]));
    assert_eq!(archive["unsupported_goals"], json!([]));
    let goals = archive["goals"].as_array().unwrap();
    assert_eq!(goals.len(), 4);
    let nested_true = goals
        .iter()
        .find(|entry| !entry["prerequisite"].is_null() && entry["goal"]["outcome"] == true)
        .unwrap();
    let before = selection["activation"]["before"].as_array().unwrap();
    let after = selection["activation"]["after"].as_array().unwrap();
    assert_eq!(before.len(), 2);
    assert!(before.contains(&nested_true["prerequisite"]));
    assert!(!before.contains(&nested_true["goal"]));
    assert_eq!(after, &[nested_true["goal"].clone()]);
    let id = nested_true["representative"]["candidate_id"]
        .as_u64()
        .unwrap();
    let candidate = guided
        .archive
        .iter()
        .find(|candidate| candidate.id == id)
        .unwrap();
    assert_eq!(candidate.arguments, [7]);
    assert!(candidate.parent_id.is_some());
    let replay = fs::read_to_string(output.join("verification.stdout")).unwrap();
    assert!(replay.contains(&format!("rusty_tests::case_{id} ... ok")));
    assert!(!output.join("crate/src/rusty_monitor.rs").exists());
    assert_eq!(
        fs::read_to_string(fixture.0.join("input/src/lib.rs")).unwrap(),
        source
    );
}

#[test]
fn dynamosa_activates_mixed_goals_only_through_observed_outcomes() {
    let source = r#"
pub fn classify(x: i32) -> i32 {
    if x < 10 {
        match x {
            -1 => std::hint::black_box(1),
            1 => {
                if std::hint::black_box(x) > -42 {
                    std::hint::black_box(2)
                } else {
                    std::hint::black_box(3)
                }
            }
            _ => {
                if std::hint::black_box(x) == 40 {
                    std::hint::black_box(4)
                } else {
                    std::hint::black_box(5)
                }
            }
        }
    } else {
        std::hint::black_box(6)
    }
}
"#;
    let fixture = Fixture::new(source);
    let run = |name, algorithm| {
        let mut config = fixture.config(name);
        config.samples = 9;
        search_with_algorithm(config, algorithm).unwrap()
    };
    let baseline = run("seeded", Algorithm::ConstantSeeding);
    let guided = run("dynamic", Algorithm::DynaMosa);
    assert_eq!((guided.passed, guided.failed), (9, 0));
    assert_eq!(guided.candidates[..8], baseline.candidates[..8]);
    assert!(guided.covered_blocks > baseline.covered_blocks);

    let output = fixture.0.join("dynamic");
    let analysis: Analysis =
        serde_json::from_slice(&fs::read(output.join("mir.json")).unwrap()).unwrap();
    let classify = analysis
        .functions
        .iter()
        .find(|f| f.name == "classify")
        .unwrap();
    let arm = classify
        .match_arms
        .iter()
        .find(|arm| arm.value == 1)
        .unwrap();
    let arm_goal = json!({
        "function_id": classify.trace_id, "source_block": arm.block, "target_block": arm.target,
    });
    let first = json_file(&output.join("generations/1/selection.json"));
    let second = json_file(&output.join("generations/2/selection.json"));
    let archive = json_file(&output.join("branch-archive.json"));
    assert_eq!(first["schema_version"], 2);
    assert_eq!(archive["schema_version"], 2);
    let goals = archive["goals"].as_array().unwrap();
    let arm_entry = goals
        .iter()
        .find(|entry| entry["goal"] == arm_goal)
        .unwrap();
    let arm_branch = goals
        .iter()
        .find(|entry| entry["prerequisite"] == arm_goal && entry["goal"]["outcome"] == true)
        .unwrap();
    let arm_branch_false = goals
        .iter()
        .find(|entry| entry["prerequisite"] == arm_goal && entry["goal"]["outcome"] == false)
        .unwrap();
    let before = first["activation"]["before"].as_array().unwrap();
    assert!(before.contains(&arm_entry["prerequisite"]));
    assert!(!before.contains(&arm_goal));
    assert_eq!(first["activation"]["after"], json!([arm_goal]));
    assert_eq!(
        second["activation"]["after"],
        json!([arm_branch_false["goal"]])
    );
    // Neither outcome of the Boolean branch in the default arm is eligible.
    let unsupported = archive["unsupported_goals"].as_array().unwrap();
    assert_eq!(unsupported.len(), 2);
    assert!(unsupported.iter().all(|goal| goal.get("outcome").is_some()));

    let child = &guided.candidates[8];
    assert_eq!(child.parent_id, Some(4));
    assert_eq!(child.arguments, [1]);
    assert_eq!(arm_entry["representative"]["candidate_id"], child.id);
    assert_eq!(arm_branch["representative"]["candidate_id"], child.id);
    assert!(guided.archive.iter().any(|case| case.id == child.id));
    let replay = fs::read_to_string(output.join("verification.stdout")).unwrap();
    assert!(replay.contains(&format!("rusty_tests::case_{} ... ok", child.id)));
    assert!(!output.join("crate/src/rusty_monitor.rs").exists());
    assert_eq!(
        fs::read_to_string(fixture.0.join("input/src/lib.rs")).unwrap(),
        source
    );
}

#[test]
fn dynamosa_replaces_an_earlier_longer_test_for_the_same_measured_goal() {
    let fixture = Fixture::new(
        r#"
pub fn a_long(x: i32, _second: i32) -> i32 { z_goal(x) }
pub fn z_goal(x: i32) -> i32 {
    if x == 7 { std::hint::black_box(1) } else { std::hint::black_box(2) }
}
"#,
    );
    let mut config = fixture.config("dynamic");
    config.samples = 8;
    let summary = search_with_algorithm(config, Algorithm::DynaMosa).unwrap();
    let output = fixture.0.join("dynamic");
    let archive = json_file(&output.join("branch-archive.json"));
    let goals = archive["goals"].as_array().unwrap();
    let otherwise = goals
        .iter()
        .find(|entry| entry["goal"]["outcome"] == false)
        .unwrap();
    let first = &super::evaluation::read_report(&output)["cases"][0];
    assert_eq!(summary.candidates[0].function, "a_long");
    assert!(
        first["branch_fitness"]
            .as_array()
            .unwrap()
            .iter()
            .any(|fitness| {
                fitness["function_id"] == otherwise["goal"]["function_id"]
                    && fitness["outcome"] == false
                    && fitness["score"] == 0.0
            })
    );
    let winner = otherwise["representative"]["candidate_id"]
        .as_u64()
        .unwrap();
    assert_ne!(winner, 1);
    assert_eq!(otherwise["representative"]["statements"], 2);
    assert!(
        summary
            .archive
            .iter()
            .any(|candidate| candidate.id == winner && candidate.function == "z_goal")
    );
    // The branch representative is shorter, but the normal-flow block unique
    // to the wrapper is still preserved in the exported test suite.
    assert!(summary.archive.iter().any(|candidate| candidate.id == 1));
    assert_eq!(summary.covered_blocks, summary.total_blocks);
}

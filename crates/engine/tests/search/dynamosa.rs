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

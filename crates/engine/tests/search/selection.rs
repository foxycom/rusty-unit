use super::*;
use rusty_unit_engine::{Algorithm, search_with_algorithm};
use serde_json::{Value, json};

#[test]
fn fixed_targets_select_measured_parents_and_improve_the_nested_branch() {
    let source = include_str!("../../examples/fixed-target-selection/src/lib.rs");
    let fixture = Fixture::new(source);
    let run = |name, algorithm| {
        let mut config = fixture.config(name);
        config.samples = 32;
        search_with_algorithm(config, algorithm).unwrap()
    };
    let baseline = run("baseline", Algorithm::ConstantSeeding);
    let guided = run("selected", Algorithm::FixedTargetSelection);
    let repeat = run("repeat", Algorithm::FixedTargetSelection);
    assert_eq!(guided.candidates.len(), baseline.candidates.len());
    assert_eq!(guided.passed, 32);
    assert_eq!(guided.failed, 0);
    assert_eq!(guided.candidates[..8], baseline.candidates[..8]);
    assert_eq!(guided.total_blocks, baseline.total_blocks);
    assert!(guided.covered_blocks > baseline.covered_blocks);
    assert_eq!(guided.candidates, repeat.candidates);
    assert_eq!(guided.archive, repeat.archive);
    let root = fixture.0.join("selected");
    let first = root.join("generations/1");
    let selection: Value =
        serde_json::from_slice(&fs::read(first.join("selection.json")).unwrap()).unwrap();
    assert_eq!(selection["schema_version"], 1);
    let target = &selection["targets"][0];
    assert_eq!(target["target"], "nested");
    let preferred = target["fronts"][0][0].as_u64().unwrap();
    let parent = &guided.candidates[(preferred - 1) as usize];
    assert_eq!(parent.arguments, [9]);
    assert_ne!(
        preferred, 8,
        "preference must not merely pick the last seed"
    );
    assert_eq!(guided.candidates[8].parent_id, Some(preferred));
    assert_eq!(target["parents"][0], preferred);
    assert!(
        guided
            .archive
            .iter()
            .any(|case| case.arguments == [7] && case.parent_id.is_some())
    );
    assert_eq!(
        super::evaluation::read_report(&root)["cases"]
            .as_array()
            .unwrap()
            .len(),
        32
    );
    assert!(!root.join("crate/src/rusty_monitor.rs").exists());
    assert_eq!(
        fs::read_to_string(fixture.0.join("input/src/lib.rs")).unwrap(),
        source
    );
}

#[test]
fn fixed_targets_select_match_arm_parents_without_changing_dynamosa() {
    let source = r#"
pub fn classify(x: i32) -> i32 {
    match x {
        -1 => std::hint::black_box(1),
         1 => std::hint::black_box(2),
         _ => std::hint::black_box(3),
    }
}
"#;
    let fixture = Fixture::new(source);
    let run = |name, algorithm| {
        let mut config = fixture.config(name);
        config.samples = 9;
        search_with_algorithm(config, algorithm).unwrap()
    };
    let baseline = run("baseline", Algorithm::ConstantSeeding);
    let guided = run("selected", Algorithm::FixedTargetSelection);
    let repeat = run("repeat", Algorithm::FixedTargetSelection);
    let dynamic = run("dynamic", Algorithm::DynaMosa);
    for summary in [&baseline, &guided, &repeat, &dynamic] {
        assert_eq!((summary.passed, summary.failed), (9, 0));
        assert_eq!(summary.total_blocks, baseline.total_blocks);
        assert_eq!(summary.candidates[..8], baseline.candidates[..8]);
    }
    assert_eq!(guided.candidates, repeat.candidates);
    assert_eq!(guided.archive, repeat.archive);
    assert!(guided.covered_blocks > baseline.covered_blocks);

    let root = fixture.0.join("selected");
    let first = root.join("generations/1");
    let report = super::evaluation::read_report(&first);
    assert_eq!(report["branch_goals"], json!([]));
    assert_eq!(report["match_arm_goals"].as_array().unwrap().len(), 2);
    let analysis: Analysis =
        serde_json::from_slice(&fs::read(root.join("mir.json")).unwrap()).unwrap();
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
    let case_distance = |case: &Value| {
        case["match_arm_fitness"]
            .as_array()
            .unwrap()
            .iter()
            .find(|goal| {
                goal["function_id"] == classify.trace_id
                    && goal["source_block"] == arm.block
                    && goal["target_block"] == arm.target
            })
            .unwrap()["branch_distance"]
            .as_u64()
            .unwrap()
    };
    let ranking: Value =
        serde_json::from_slice(&fs::read(first.join("selection.json")).unwrap()).unwrap();
    // The -1 arm was already covered; only the unhit +1 arm contributes a
    // preference winner. Its nearest seed is candidate 4 (input 0).
    assert_eq!(ranking["targets"][0]["fronts"][0], json!([4]));
    assert_eq!(guided.candidates[3].arguments, [0]);
    assert_eq!(case_distance(&report["cases"][3]), 1);
    let child = &guided.candidates[8];
    assert_eq!(child.parent_id, Some(4));
    assert_eq!(child.arguments, [1]);
    let aggregated = super::evaluation::read_report(&root);
    assert_eq!(case_distance(&aggregated["cases"][8]), 0);
    assert!(guided.archive.iter().any(|case| case.id == child.id));
    assert_eq!(dynamic.candidates[8].parent_id, Some(1));
    let verification = fs::read_to_string(root.join("verification.stdout")).unwrap();
    assert!(verification.contains("test result: ok."));
    assert!(!root.join("crate/src/rusty_monitor.rs").exists());
    assert_eq!(
        fs::read_to_string(fixture.0.join("input/src/lib.rs")).unwrap(),
        source
    );
}

#[test]
fn fixed_targets_never_select_a_failed_case() {
    let fixture = Fixture::new(
        "pub fn reject(x:i32) -> i32 { if x == 10 { panic!(\"fixture rejection\") } x }",
    );
    let mut config = fixture.config("selected");
    config.samples = 9;
    let summary = search_with_algorithm(config, Algorithm::FixedTargetSelection).unwrap();
    assert_eq!(summary.candidates[0].arguments, [10]);
    let root = fixture.0.join("selected");
    let report = super::evaluation::read_report(&root);
    assert_eq!(report["cases"][0]["outcome"], "failed");
    let parent = summary.candidates[8].parent_id.unwrap();
    assert_eq!(report["cases"][parent as usize - 1]["outcome"], "passed");
    let ranking: Value =
        serde_json::from_slice(&fs::read(root.join("generations/1/selection.json")).unwrap())
            .unwrap();
    for front in ranking["targets"][0]["fronts"].as_array().unwrap() {
        assert!(front.as_array().unwrap().iter().all(|id| id != 1));
    }
}

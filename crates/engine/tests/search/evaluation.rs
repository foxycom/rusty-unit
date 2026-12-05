use super::*;
use rusty_unit_engine::{Algorithm, search_with_algorithm};
use serde_json::{Value, json};
use std::path::Path;

pub(super) fn read_report(output: &Path) -> Value {
    serde_json::from_slice(&fs::read(output.join("evaluations.json")).unwrap()).unwrap()
}

#[test]
fn evaluation_reports_real_nested_fitness_without_scoring_unvisited_functions() {
    let fixture = Fixture::new(
        r#"
pub fn nested(x: i32) -> i32 {
    if x < 10 {
        if x == 5 {
            std::hint::black_box(1)
        } else {
            std::hint::black_box(2)
        }
    } else {
        std::hint::black_box(3)
    }
}

pub fn unrelated(x: i32) -> i32 {
    if x < 0 { std::hint::black_box(4) } else { std::hint::black_box(5) }
}
"#,
    );
    let run = |name| {
        let mut config = fixture.config(name);
        config.samples = 12;
        search_with_algorithm(config, Algorithm::ConstantSeeding).unwrap()
    };
    let summary = run("first");
    run("repeat");
    let root = fixture.0.join("first");
    let report = read_report(&root);
    assert_eq!(report, read_report(&fixture.0.join("repeat")));
    assert_eq!(report["schema_version"], 1);
    assert_eq!(report["status"], "complete");
    assert_eq!(report["total_blocks"], summary.total_blocks);
    let mir: Analysis = serde_json::from_slice(&fs::read(root.join("mir.json")).unwrap()).unwrap();
    let nested = mir.functions.iter().find(|f| f.name == "nested").unwrap();
    let inner = nested
        .branches
        .iter()
        .find(|b| b.operator.as_deref() == Some("eq"))
        .unwrap();
    let unrelated = mir
        .functions
        .iter()
        .find(|f| f.name == "unrelated")
        .unwrap();
    assert!(
        report["branch_goals"]
            .as_array()
            .unwrap()
            .iter()
            .any(|goal| { goal["function_id"] == unrelated.trace_id })
    );
    for (argument, approach, distance) in [(5, 0, 0), (10, 1, 1)] {
        let candidate = summary
            .candidates
            .iter()
            .find(|case| case.function == "nested" && case.arguments == [argument])
            .unwrap();
        let evaluated = &report["cases"][candidate.id as usize - 1];
        assert_eq!(evaluated["id"], candidate.id);
        assert_eq!(evaluated["outcome"], "passed");
        let fitness = evaluated["branch_fitness"].as_array().unwrap();
        assert!(
            fitness
                .iter()
                .all(|goal| goal["function_id"] == nested.trace_id)
        );
        let inner_true = fitness
            .iter()
            .find(|goal| goal["source_block"] == inner.block && goal["outcome"] == true)
            .unwrap();
        assert_eq!(inner_true["approach_level"], approach);
        assert_eq!(inner_true["branch_distance"], distance);
        assert_eq!(inner_true["precise"], true);
        assert_eq!(
            inner_true["score"],
            if argument == 5 {
                json!(0.0)
            } else {
                json!(1.5)
            }
        );
    }
}

#[test]
fn evaluation_reports_compiler_rejection_without_claiming_candidates_ran() {
    let fixture = Fixture::new(
        r#"
#[cfg(test)]
compile_error!("only the generated test build should fail");
pub fn target(x: i32) -> i32 { x }
"#,
    );
    let mut config = fixture.config("rejected");
    config.samples = 3;
    let error = search(config).unwrap_err();
    assert!(error.contains("compilation failed"), "{error}");
    let result = fixture.0.join("rejected");
    let report = read_report(&result);
    assert_eq!(report["status"], "compilation_failed");
    assert_eq!(report["cases"].as_array().unwrap().len(), 3);
    for case in report["cases"].as_array().unwrap() {
        assert_eq!(case["outcome"], "not_run");
        assert_eq!(case["covered_blocks"], json!([]));
        assert_eq!(case["branch_fitness"], json!([]));
    }
    assert!(!result.join("summary.json").exists());
}

#[test]
fn evaluation_reports_incomplete_harness_results_without_publishing_coverage() {
    let fixture = Fixture::new("pub fn target(_: i32) { std::process::exit(0); }");
    let mut config = fixture.config("incomplete");
    config.samples = 2;
    let error = search(config).unwrap_err();
    assert!(error.contains("incomplete"), "{error}");
    let result = fixture.0.join("incomplete");
    let report = read_report(&result);
    assert_eq!(report["status"], "incomplete_feedback");
    assert_eq!(report["cases"].as_array().unwrap().len(), 2);
    for case in report["cases"].as_array().unwrap() {
        assert_eq!(case["outcome"], "unknown");
        assert_eq!(case["covered_blocks"], json!([]));
    }
    assert!(!result.join("summary.json").exists());
}

#[test]
fn evaluation_withholds_measurements_if_a_passing_test_has_a_corrupt_trace() {
    let fixture = Fixture::new(
        r#"
pub fn target(_: i32) {
    use std::io::Write;
    let path = std::env::var_os("RU_TRACE_FILE").unwrap();
    let mut trace = std::fs::OpenOptions::new().append(true).open(path).unwrap();
    writeln!(trace, "malformed fixture record").unwrap();
}
"#,
    );
    let mut config = fixture.config("corrupt");
    config.samples = 1;
    let error = search(config).unwrap_err();
    assert!(error.contains("invalid trace"), "{error}");
    let result = fixture.0.join("corrupt");
    let report = read_report(&result);
    assert_eq!(report["status"], "incomplete_feedback");
    let case = &report["cases"][0];
    assert_eq!(case["outcome"], "passed");
    assert_eq!(case["covered_blocks"], json!([]));
    assert_eq!(case["branch_fitness"], json!([]));
    assert!(!result.join("summary.json").exists());
}

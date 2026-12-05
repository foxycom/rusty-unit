use super::{Fixture, assert_archived_program};
use rusty_unit_core::test_case::{Literal, Signatures, Statement, Structs, TestCase};
use rusty_unit_engine::{Algorithm, search_with_algorithm};
use std::fs;

const SOURCE: &str = r#"
pub struct Sample {
    pub number: i32,
    pub enabled: bool,
}

pub fn inspect(sample: Sample) -> i32 {
    if sample.enabled {
        sample.number.signum()
    } else {
        0
    }
}

pub fn no_inputs() -> i32 {
    7
}
"#;

#[test]
fn structural_search_edits_real_method_programs_and_replays_its_archive() {
    use rusty_unit_core::associated::MethodSignatures;

    let source = include_str!("../../examples/methods/src/lib.rs");
    let fixture = Fixture::new(source);
    let run = |name| {
        let mut config = fixture.config(name);
        config.samples = 32;
        search_with_algorithm(config, Algorithm::StructuralMutation).unwrap()
    };
    let summary = run("structural");
    let repeated = run("repeat");
    assert_eq!(summary.algorithm, "structural-mutation");
    assert_eq!(summary.candidates.len(), 32);
    assert_eq!(summary.passed + summary.failed, 32);
    assert_eq!(summary.candidates, repeated.candidates);
    assert_eq!(summary.archive, repeated.archive);
    assert!(!summary.archive.is_empty());
    let result = fixture.0.join("structural");
    let ir_bytes = fs::read(result.join("test-cases.json")).unwrap();
    assert_eq!(
        ir_bytes,
        fs::read(fixture.0.join("repeat/test-cases.json")).unwrap()
    );
    let ir: serde_json::Value = serde_json::from_slice(&ir_bytes).unwrap();
    let signatures: Signatures = serde_json::from_value(ir["signatures"].clone()).unwrap();
    let structs: Structs = serde_json::from_value(ir["structs"].clone()).unwrap();
    let methods: MethodSignatures = serde_json::from_value(ir["methods"].clone()).unwrap();
    let programs: Vec<TestCase> = ir["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|case| serde_json::from_value(case["program"].clone()).unwrap())
        .collect();
    let archive_source = fs::read_to_string(result.join("crate/src/lib.rs")).unwrap();
    let verification = fs::read_to_string(result.join("verification.stdout")).unwrap();
    let mut inserted = false;
    let mut removed = false;
    for (case, program) in summary.candidates.iter().zip(&programs) {
        let rust = program
            .render_with_methods(&signatures, &structs, &methods)
            .unwrap();
        let paths: Vec<_> = program
            .statements
            .iter()
            .filter_map(Statement::call_path)
            .collect();
        assert_eq!(case.call_sequence, paths);
        assert!(paths.iter().any(|path| path == "Point::new"));
        let slots: Vec<_> = program
            .statements
            .iter()
            .filter_map(|statement| match statement {
                Statement::Literal {
                    value: Literal::I32(value),
                    ..
                } => Some(*value),
                Statement::Literal {
                    value: Literal::Bool(value),
                    ..
                } => Some(i32::from(*value)),
                _ => None,
            })
            .collect();
        assert_eq!(case.arguments, slots);
        if let Some(parent) = case.parent_id {
            let parent_len = programs[parent as usize - 1].statements.len();
            inserted |= program.statements.len() > parent_len;
            removed |= program.statements.len() < parent_len;
        }
        if summary.archive.contains(case) {
            assert_archived_program(&archive_source, &rust);
            assert!(verification.contains(&format!("rusty_tests::case_{} ... ok", case.id)));
        }
    }
    assert!(inserted && removed);
    assert!(!archive_source.contains("rusty_monitor"));
    assert!(!result.join("crate/src/rusty_monitor.rs").exists());
    assert_eq!(
        fs::read(fixture.0.join("input/src/lib.rs")).unwrap(),
        source.as_bytes()
    );
}

#[test]
fn mutation_preserves_typed_program_shape_and_uses_the_same_budget_as_random_search() {
    let fixture = Fixture::new(SOURCE);
    let run = |name, algorithm| {
        let mut config = fixture.config(name);
        config.samples = 24;
        search_with_algorithm(config, algorithm).unwrap()
    };
    let random = run("baseline", Algorithm::RandomSearch);
    let mutation = run("mutation", Algorithm::ScalarMutation);
    let repeated = run("repeat", Algorithm::ScalarMutation);
    assert_eq!(random.algorithm, "random-search");
    assert_eq!(mutation.algorithm, "scalar-mutation");
    assert_eq!(mutation.seed, random.seed);
    assert_eq!(mutation.candidates.len(), 24);
    assert_eq!(mutation.candidates.len(), random.candidates.len());
    assert_eq!(mutation.total_blocks, random.total_blocks);
    assert_eq!(mutation.passed, 24);
    assert_eq!(mutation.failed, 0);
    assert_eq!(random.passed + random.failed, 24);
    assert_eq!(mutation.candidates, repeated.candidates);
    assert_eq!(mutation.archive, repeated.archive);
    assert_eq!(mutation.covered_blocks, repeated.covered_blocks);
    assert_eq!(&mutation.candidates[..2], &random.candidates[..2]);
    assert!(
        random
            .candidates
            .iter()
            .all(|case| case.parent_id.is_none())
    );

    let result = fixture.0.join("mutation");
    let ir_bytes = fs::read(result.join("test-cases.json")).unwrap();
    assert_eq!(
        ir_bytes,
        fs::read(fixture.0.join("repeat/test-cases.json")).unwrap()
    );
    let ir: serde_json::Value = serde_json::from_slice(&ir_bytes).unwrap();
    let signatures: Signatures = serde_json::from_value(ir["signatures"].clone()).unwrap();
    let structs: Structs = serde_json::from_value(ir["structs"].clone()).unwrap();
    let programs: Vec<TestCase> = ir["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|case| serde_json::from_value(case["program"].clone()).unwrap())
        .collect();
    let archived_rust = fs::read_to_string(result.join("crate/src/lib.rs")).unwrap();
    let verification = fs::read_to_string(result.join("verification.stdout")).unwrap();
    let mut mutated_integer = false;
    let mut mutated_boolean = false;
    for (index, (case, child)) in mutation.candidates.iter().zip(&programs).enumerate() {
        let rendered = child.render_with_structs(&signatures, &structs).unwrap();
        if mutation.archive.contains(case) {
            assert_archived_program(&archived_rust, &rendered);
            assert!(verification.contains(&format!("rusty_tests::case_{} ... ok", case.id)));
        }
        if case.function == "no_inputs" {
            assert!(case.arguments.is_empty());
            assert_eq!(case.parent_id, None);
            assert_eq!(child, &programs[1]);
            continue;
        }
        if index < 2 {
            assert_eq!(case.parent_id, None);
            continue;
        }
        let parent = &mutation.candidates[index - 2];
        assert_eq!(case.parent_id, Some(parent.id));
        assert_eq!(child.statements.len(), programs[index - 2].statements.len());
        let mut differences = 0;
        for (old, new) in programs[index - 2].statements.iter().zip(&child.statements) {
            if old == new {
                continue;
            }
            differences += 1;
            let (
                Statement::Literal {
                    result: old_id,
                    value: old,
                },
                Statement::Literal {
                    result: new_id,
                    value: new,
                },
            ) = (old, new)
            else {
                panic!("mutation changed a non-literal statement");
            };
            assert_eq!(old_id, new_id);
            match (old, new) {
                (Literal::I32(old), Literal::I32(new)) => {
                    mutated_integer = true;
                    assert_eq!(old.abs_diff(*new), 1);
                    assert_eq!(case.arguments, [*new, parent.arguments[1]]);
                }
                (Literal::Bool(old), Literal::Bool(new)) => {
                    mutated_boolean = true;
                    assert_ne!(old, new);
                    assert_eq!(case.arguments, [parent.arguments[0], i32::from(*new)]);
                }
                _ => panic!("mutation changed a literal's type"),
            }
        }
        assert_eq!(differences, 1);
    }
    assert!(mutated_integer && mutated_boolean);
    assert!(!archived_rust.contains("rusty_monitor"));
    assert!(!result.join("crate/src/rusty_monitor.rs").exists());
    assert_eq!(
        fs::read(fixture.0.join("input/src/lib.rs")).unwrap(),
        SOURCE.as_bytes()
    );
    assert!(!fixture.0.join("input/target").exists());
}

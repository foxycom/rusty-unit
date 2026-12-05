use super::*;
use rusty_unit_core::associated::MethodSignatures;
use rusty_unit_core::test_case::{FactoryInput, Signatures, Structs, TestCase};
use rusty_unit_engine::{Algorithm, search_with_algorithm};

#[test]
fn comparison_seeds_improve_equal_budget_coverage_and_replay() {
    let source = include_str!("../../examples/constant-seeding/src/lib.rs");
    let fixture = Fixture::new(source);
    let run = |name, algorithm| {
        let mut config = fixture.config(name);
        config.samples = 12;
        search_with_algorithm(config, algorithm).unwrap()
    };
    let baseline = run("baseline", Algorithm::RandomSearch);
    let seeded = run("seeded", Algorithm::ConstantSeeding);
    let repeated = run("repeated", Algorithm::ConstantSeeding);
    assert_eq!(baseline.candidates.len(), seeded.candidates.len());
    assert_eq!(seeded.candidates.len(), 12);
    assert_eq!(seeded.passed, seeded.candidates.len());
    assert_eq!(seeded.failed, 0);
    assert_eq!(seeded.total_blocks, baseline.total_blocks);
    assert_eq!(seeded.covered_blocks, seeded.total_blocks);
    assert!(seeded.covered_blocks > baseline.covered_blocks);
    assert_eq!(seeded.candidates, repeated.candidates);
    assert_eq!(seeded.archive, repeated.archive);

    let read_mir = |name| -> Analysis {
        serde_json::from_slice(&fs::read(fixture.0.join(name).join("mir.json")).unwrap()).unwrap()
    };
    let baseline_mir = read_mir("baseline");
    let seeded_mir = read_mir("seeded");
    assert_eq!(baseline_mir.schema_version, 1);
    assert!(baseline_mir.comparison_constants.is_empty());
    assert_eq!(seeded_mir.schema_version, 2);
    assert_eq!(
        seeded_mir.comparison_constants,
        BTreeMap::from([("rare_value".into(), vec![-123_456_789])])
    );

    let expected_seeds = [-123_456_789, -123_456_790, -123_456_788];
    for (before, after) in baseline.candidates.iter().zip(&seeded.candidates) {
        assert_eq!(before.function, after.function);
        assert!(after.parent_id.is_none());
        match before.id {
            1 | 5 | 9 => {
                assert_eq!(
                    after.arguments,
                    [expected_seeds[(before.id as usize - 1) / 4]]
                );
            }
            _ => assert_eq!(before, after),
        }
    }
    assert!(seeded.archive.iter().any(
        |candidate| candidate.function == "rare_value" && candidate.arguments == [-123_456_789]
    ));
    let result = fixture.0.join("seeded");
    let archive_source = fs::read_to_string(result.join("crate/src/lib.rs")).unwrap();
    assert!(archive_source.contains("crate::rare_value"));
    assert!(!archive_source.contains("rusty_monitor"));
    assert!(!result.join("crate/src/rusty_monitor.rs").exists());
    assert_eq!(
        fs::read_to_string(fixture.0.join("input/src/lib.rs")).unwrap(),
        source
    );
}

#[test]
fn factory_seeds_bind_and_consume_exact_types_and_replay() {
    let source = include_str!("../../examples/callable-seeding/src/lib.rs");
    let fixture = Fixture::new(source);
    let run = |name, algorithm| {
        let mut config = fixture.config(name);
        config.samples = 12;
        search_with_algorithm(config, algorithm).unwrap()
    };
    let baseline = run("baseline", Algorithm::RandomSearch);
    let seeded = run("seeded", Algorithm::CallableSeeding);
    let repeated = run("repeat", Algorithm::CallableSeeding);
    assert_eq!(seeded.candidates.len(), baseline.candidates.len());
    assert_eq!(seeded.candidates.len(), 12);
    assert_eq!(seeded.passed, 12);
    assert_eq!(seeded.failed, 0);
    assert_eq!(seeded.total_blocks, baseline.total_blocks);
    assert_eq!(seeded.covered_blocks, seeded.total_blocks);
    assert!(seeded.covered_blocks > baseline.covered_blocks);
    assert_eq!(seeded.candidates, repeated.candidates);
    assert_eq!(seeded.archive, repeated.archive);

    let root = fixture.0.join("seeded");
    let analysis = serde_json::from_slice(&fs::read(root.join("mir.json")).unwrap()).unwrap();
    let trace = fs::read_to_string(root.join("traces.txt")).unwrap();
    let entries = observed_entries(&trace, &analysis);
    let ir_bytes = fs::read(root.join("test-cases.json")).unwrap();
    assert_eq!(
        ir_bytes,
        fs::read(fixture.0.join("repeat/test-cases.json")).unwrap()
    );
    let ir: serde_json::Value = serde_json::from_slice(&ir_bytes).unwrap();
    assert_eq!(ir["schema_version"], 7);
    let signatures: Signatures = serde_json::from_value(ir["signatures"].clone()).unwrap();
    let structs: Structs = serde_json::from_value(ir["structs"].clone()).unwrap();
    let methods: MethodSignatures = serde_json::from_value(ir["methods"].clone()).unwrap();

    for (index, (before, after)) in baseline
        .candidates
        .iter()
        .zip(&seeded.candidates)
        .enumerate()
    {
        assert_eq!(before.function, after.function);
        if index / 3 % 2 == 1 || after.function == "consume_bool" {
            assert_eq!(before, after);
            continue;
        }
        let factory = if after.function == "consume_sample" {
            assert_eq!(after.arguments.len(), 3);
            assert_eq!(after.arguments[0], before.arguments[0]);
            assert!(matches!(after.arguments[1], 0 | 1));
            assert_eq!(after.arguments[2], before.arguments[3]);
            "Sample::from_flag"
        } else {
            assert_eq!(after.function, "consume_i32");
            assert!(after.arguments.is_empty());
            "Packet::<i32>::create"
        };
        assert_eq!(after.call_sequence, [factory, after.function.as_str()]);
        assert_eq!(entries[&after.id], [factory, after.function.as_str()]);
        let mut program: TestCase =
            serde_json::from_value(ir["cases"][index]["program"].clone()).unwrap();
        program
            .validate_with_methods(&signatures, &structs, &methods)
            .unwrap();
        program
            .statements
            .push(program.statements.last().unwrap().clone());
        assert!(
            program
                .validate_with_methods(&signatures, &structs, &methods)
                .unwrap_err()
                .contains("use after move")
        );
    }
    assert!(
        TestCase::from_factory_inputs(
            "consume_bool",
            &[],
            &signatures,
            &structs,
            &methods,
            FactoryInput {
                parameter: 0,
                path: "Packet::<i32>::create"
            },
        )
        .unwrap_err()
        .contains("does not construct the selected argument type")
    );
    let archive_source = fs::read_to_string(root.join("crate/src/lib.rs")).unwrap();
    assert!(archive_source.contains("crate::Sample::from_flag("));
    assert!(archive_source.contains("crate::Packet::<i32>::create("));
    assert!(!archive_source.contains("rusty_monitor"));
    assert_eq!(
        fs::read_to_string(fixture.0.join("input/src/lib.rs")).unwrap(),
        source
    );
}

use super::*;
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

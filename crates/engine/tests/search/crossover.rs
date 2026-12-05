use super::*;
use rusty_unit_core::test_case::{Signatures, Statement, TestCase};
use rusty_unit_engine::{Algorithm, search_with_algorithm};

#[test]
fn crossover_matches_seed_budget_and_replays_a_child_with_two_parents() {
    let source = include_str!("../../examples/crossover/src/lib.rs");
    let fixture = Fixture::new(source);
    let run = |name, algorithm| {
        let mut config = fixture.config(name);
        config.samples = 24;
        search_with_algorithm(config, algorithm).unwrap()
    };
    let baseline = run("seeded", Algorithm::ConstantSeeding);
    let crossover = run("crossover", Algorithm::Crossover);
    let repeated = run("repeat", Algorithm::Crossover);
    assert_eq!(baseline.candidates.len(), crossover.candidates.len());
    assert_eq!(baseline.candidates[0].arguments, [-123_456_789]);
    assert_eq!(crossover.passed, 24);
    assert_eq!(crossover.failed, 0);
    assert_eq!(baseline.total_blocks, crossover.total_blocks);
    assert_eq!(crossover.covered_blocks, crossover.total_blocks);
    assert!(crossover.covered_blocks > baseline.covered_blocks);
    assert_eq!(crossover.candidates, repeated.candidates);
    assert_eq!(crossover.archive, repeated.archive);

    let root = fixture.0.join("crossover");
    let ir_bytes = fs::read(root.join("test-cases.json")).unwrap();
    assert_eq!(
        ir_bytes,
        fs::read(fixture.0.join("repeat/test-cases.json")).unwrap()
    );
    let ir: serde_json::Value = serde_json::from_slice(&ir_bytes).unwrap();
    let signatures: Signatures = serde_json::from_value(ir["signatures"].clone()).unwrap();
    let programs: Vec<TestCase> = ir["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|case| serde_json::from_value(case["program"].clone()).unwrap())
        .collect();
    let analysis = serde_json::from_slice(&fs::read(root.join("mir.json")).unwrap()).unwrap();
    let trace = fs::read_to_string(root.join("traces.txt")).unwrap();
    let entries = observed_entries(&trace, &analysis);

    let mut fell_back = false;
    for (index, candidate) in crossover.candidates.iter().enumerate() {
        let program = &programs[index];
        program.validate(&signatures).unwrap();
        let Some(donor) = candidate.donor_id else {
            assert_eq!(candidate, &baseline.candidates[index]);
            fell_back |= index >= 2;
            continue;
        };
        let parent = candidate.parent_id.unwrap();
        assert_eq!(parent, candidate.id - 1);
        assert_eq!(donor, candidate.id - 2);
        let left = &programs[parent as usize - 1];
        let right = &programs[donor as usize - 1];
        assert!((1..=left.statements.len()).any(|end| {
            let Some(start) = program
                .statements
                .len()
                .checked_sub(end)
                .and_then(|suffix_len| right.statements.len().checked_sub(suffix_len))
            else {
                return false;
            };
            left.crossover_at(end, right, start, 256).as_ref() == Some(program)
        }));
        let calls: Vec<_> = program
            .statements
            .iter()
            .filter_map(Statement::call_path)
            .collect();
        assert_eq!(candidate.call_sequence, calls);
        assert_eq!(entries[&candidate.id], calls);
    }
    assert!(fell_back);
    let child = crossover
        .archive
        .iter()
        .find(|candidate| candidate.donor_id.is_some())
        .unwrap();
    assert!(child.arguments.windows(2).any(|pair| pair[0] != pair[1]));
    let verification = fs::read_to_string(root.join("verification.stdout")).unwrap();
    assert!(verification.contains(&format!("rusty_tests::case_{} ... ok", child.id)));
    assert!(!root.join("crate/src/rusty_monitor.rs").exists());
    assert_eq!(
        fs::read_to_string(fixture.0.join("input/src/lib.rs")).unwrap(),
        source
    );
}

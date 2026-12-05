use super::{Analysis, Fixture, assert_archived_program, observed_entries};
use rusty_unit_core::associated::{Catalog, MethodSignatures};
use rusty_unit_core::generic::ScalarArgument;
use rusty_unit_core::test_case::{Signatures, Statement, Structs, TestCase};
use rusty_unit_engine::search;
use std::fs;

const SOURCE: &str = include_str!("../../examples/generic-methods/src/lib.rs");

#[test]
fn search_executes_the_concrete_method_chain_and_replays_its_archive() {
    let fixture = Fixture::new(SOURCE);
    let run = |name| {
        let mut config = fixture.config(name);
        config.samples = 8;
        search(config).unwrap()
    };
    let first = run("generic-methods");
    let second = run("repeat");
    assert_eq!(first.schema_version, 7);
    assert_eq!(first.candidates, second.candidates);
    assert_eq!(first.archive, second.archive);
    assert_eq!(first.passed, first.candidates.len());
    assert_eq!(first.failed, 0);
    assert!(!first.archive.is_empty());

    let result = fixture.0.join("generic-methods");
    let catalog: Catalog =
        serde_json::from_slice(&fs::read(result.join("associated.json")).unwrap()).unwrap();
    assert_eq!(catalog.schema_version, 3);
    assert_eq!(catalog.methods.len(), 4);
    assert!(catalog.methods.iter().all(|method| {
        method.call.generic_owner.as_ref().unwrap().type_argument == ScalarArgument::I32
    }));
    let bytes = fs::read(result.join("test-cases.json")).unwrap();
    assert_eq!(
        bytes,
        fs::read(fixture.0.join("repeat/test-cases.json")).unwrap()
    );
    let ir: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let signatures: Signatures = serde_json::from_value(ir["signatures"].clone()).unwrap();
    let structs: Structs = serde_json::from_value(ir["structs"].clone()).unwrap();
    let methods: MethodSignatures = serde_json::from_value(ir["methods"].clone()).unwrap();
    let mir: Analysis =
        serde_json::from_slice(&fs::read(result.join("mir.json")).unwrap()).unwrap();
    let trace = fs::read_to_string(result.join("traces.txt")).unwrap();
    let entries = observed_entries(&trace, &mir);
    let archived_rust = fs::read_to_string(result.join("crate/src/lib.rs")).unwrap();
    let verification = fs::read_to_string(result.join("verification.stdout")).unwrap();
    let expected = ["new", "read", "update", "read", "finish"]
        .map(|method| format!("Packet::<i32>::{method}"));
    let cases = ir["cases"].as_array().unwrap();
    assert_eq!(ir["schema_version"], 7);
    assert_eq!(cases.len(), first.passed);
    for (candidate, case) in first.candidates.iter().zip(cases) {
        assert_eq!(case["id"], candidate.id);
        assert_eq!(candidate.call_sequence, expected);
        assert_eq!(entries[&candidate.id], expected);
        let program: TestCase = serde_json::from_value(case["program"].clone()).unwrap();
        assert_eq!(program.statements.iter().filter(|stmt| {
            matches!(stmt, Statement::GenericAssociatedCall { owner, .. } if owner.type_argument == ScalarArgument::I32)
        }).count(), expected.len());
        let rust = program
            .render_with_methods(&signatures, &structs, &methods)
            .unwrap();
        assert!(rust.contains("crate::Packet::<i32>::update(&mut value_0, "));
        if first.archive.contains(candidate) {
            assert_archived_program(&archived_rust, &rust);
            assert!(verification.contains(&format!("rusty_tests::case_{} ... ok", candidate.id)));
        }
    }
    assert!(!archived_rust.contains("rusty_monitor"));
    assert!(!result.join("crate/src/rusty_monitor.rs").exists());
    assert!(!result.join("crate/src/branch_distance.rs").exists());
    assert_eq!(
        fs::read(fixture.0.join("input/src/lib.rs")).unwrap(),
        SOURCE.as_bytes()
    );
    assert!(!fixture.0.join("input/target").exists());
}

#[test]
fn indirect_other_monomorphization_is_not_credited_to_a_method_chain() {
    let fixture = Fixture::new(&format!(
        "{SOURCE}\n{}",
        r#"
impl Measure for bool {
    type Reading = i32;
    fn reading(self) -> i32 { i32::from(self) }
    fn changed_value(self, input: Self) -> Self { if self == input { !input } else { input } }
    fn assert_changed(self, initial: Self) { assert_ne!(self, initial); }
}
#[allow(non_snake_case)]
pub fn A_indirect(value: i32) -> i32 {
    Packet::<bool>::new(value != 0).read()
}
"#
    ));
    let mut config = fixture.config("indirect");
    config.samples = 1;
    let summary = search(config).unwrap();
    assert_eq!(summary.candidates[0].function, "A_indirect");
    assert_eq!(summary.schema_version, 2);
    let result = fixture.0.join("indirect");
    let mir: Analysis =
        serde_json::from_slice(&fs::read(result.join("mir.json")).unwrap()).unwrap();
    let trace = fs::read_to_string(result.join("traces.txt")).unwrap();
    assert_eq!(
        observed_entries(&trace, &mir)[&1],
        ["A_indirect", "Packet::<i32>::new", "Packet::<i32>::read"]
    );
    let ordinary = mir
        .functions
        .iter()
        .find(|f| f.name == "A_indirect")
        .unwrap();
    assert_eq!(
        summary.covered_blocks,
        ordinary.control_dependence.reachable_blocks.len()
    );
    assert!(summary.total_blocks > summary.covered_blocks);
}

#[test]
fn rustc_also_rejects_an_unproven_impl_and_the_wrong_receiver_type() {
    let fixture = Fixture::new(&format!(
        "{SOURCE}\n{}",
        r#"
fn rejected() {
    Packet::<bool>::new(true);
    let wrong = Packet { value: true, initial: true, updated: false };
    Packet::<i32>::read(&wrong);
}
"#
    ));
    let rejected = std::process::Command::new("cargo")
        .args(["check", "--offline", "--lib"])
        .current_dir(fixture.0.join("input"))
        .env("RUSTUP_TOOLCHAIN", rusty_unit_engine::toolchain())
        .env("CARGO_TARGET_DIR", fixture.0.join("negative-target"))
        .env("RUSTC_WRAPPER", "")
        .env("RUSTC_WORKSPACE_WRAPPER", "")
        .output()
        .unwrap();
    assert!(!rejected.status.success());
    let diagnostics = String::from_utf8_lossy(&rejected.stderr);
    for message in ["bool: Measure", "E0308"] {
        assert!(diagnostics.contains(message), "{diagnostics}");
    }
}

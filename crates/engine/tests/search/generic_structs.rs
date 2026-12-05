use super::{Analysis, Fixture, assert_archived_program, observed_entries};
use rusty_unit_core::generic::{Catalog, ScalarArgument};
use rusty_unit_core::test_case::{Signatures, Statement, Structs, TestCase};
use rusty_unit_engine::search;
use std::fs;

const SOURCE: &str = include_str!("../../examples/generic-structs/src/lib.rs");

#[test]
fn search_constructs_and_consumes_both_generic_struct_instantiations() {
    let fixture = Fixture::new(SOURCE);
    let run = |name| {
        let mut config = fixture.config(name);
        config.samples = 16;
        search(config).unwrap()
    };
    let first = run("generic-structs");
    let second = run("repeat");
    assert_eq!(first.schema_version, 6);
    assert_eq!(first.candidates, second.candidates);
    assert_eq!(first.archive, second.archive);
    assert_eq!(first.passed, first.candidates.len());
    assert_eq!(first.failed, 0);
    for function in ["consume_i32", "consume_bool"] {
        assert!(first.archive.iter().any(|case| case.function == function));
    }

    let result = fixture.0.join("generic-structs");
    let catalog: Catalog =
        serde_json::from_slice(&fs::read(result.join("generic.json")).unwrap()).unwrap();
    assert_eq!(catalog.schema_version, 2);
    assert_eq!(catalog.structs.len(), 2);
    assert_eq!(catalog.struct_consumers.len(), 2);
    let bytes = fs::read(result.join("test-cases.json")).unwrap();
    assert_eq!(
        bytes,
        fs::read(fixture.0.join("repeat/test-cases.json")).unwrap()
    );
    let ir: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let signatures: Signatures = serde_json::from_value(ir["signatures"].clone()).unwrap();
    let structs: Structs = serde_json::from_value(ir["structs"].clone()).unwrap();
    let mir: Analysis =
        serde_json::from_slice(&fs::read(result.join("mir.json")).unwrap()).unwrap();
    let trace = fs::read_to_string(result.join("traces.txt")).unwrap();
    let entries = observed_entries(&trace, &mir);
    let archived_rust = fs::read_to_string(result.join("crate/src/lib.rs")).unwrap();
    let verification = fs::read_to_string(result.join("verification.stdout")).unwrap();
    let cases = ir["cases"].as_array().unwrap();
    assert_eq!(ir["schema_version"], 6);
    assert_eq!(cases.len(), first.passed);
    for (candidate, case) in first.candidates.iter().zip(cases) {
        assert_eq!(case["id"], candidate.id);
        assert_eq!(entries[&candidate.id], [candidate.function.as_str()]);
        let program: TestCase = serde_json::from_value(case["program"].clone()).unwrap();
        let expected = if candidate.function == "consume_bool" {
            ScalarArgument::Bool
        } else {
            ScalarArgument::I32
        };
        assert!(program.statements.iter().any(|stmt| {
            matches!(stmt, Statement::ConstructGeneric { ty, .. } if ty.type_argument == expected)
        }));
        let rust = program.render_with_structs(&signatures, &structs).unwrap();
        assert!(rust.contains(&format!("crate::Packet::<{}>", expected.rust_name())));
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
fn older_ir_excludes_unsampled_generic_structs_and_consumers() {
    let fixture = Fixture::new(&format!(
        "{SOURCE}\npub fn baseline(input: i32) -> i32 {{ input }}"
    ));
    let mut config = fixture.config("baseline");
    config.samples = 1;
    let summary = search(config).unwrap();
    assert_eq!(summary.candidates[0].function, "baseline");
    assert_eq!(summary.schema_version, 2);
    let result = fixture.0.join("baseline");
    let catalog: Catalog =
        serde_json::from_slice(&fs::read(result.join("generic.json")).unwrap()).unwrap();
    assert_eq!(catalog.schema_version, 2);
    let ir: serde_json::Value =
        serde_json::from_slice(&fs::read(result.join("test-cases.json")).unwrap()).unwrap();
    assert_eq!(ir["schema_version"], 2);
    assert_eq!(ir["signatures"].as_object().unwrap().len(), 1);
    assert!(ir["structs"].as_object().unwrap().is_empty());
}

#[test]
fn rustc_rejects_reuse_and_swapping_concrete_structs() {
    let fixture = Fixture::new(&format!(
        "{SOURCE}\n{}",
        r#"
fn reused() {
    let point = Packet::<i32> { payload: 7, enabled: true };
    consume_i32(point);
    consume_i32(point);
}
fn mismatched() {
    let point = Packet::<bool> { payload: true, enabled: true };
    consume_i32(point);
}
trait I32Only {}
impl I32Only for i32 {}
struct Restricted<T: I32Only> { payload: T }
fn unsatisfied() {
    let _ = Restricted::<bool> { payload: true };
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
    for code in ["E0277", "E0308", "E0382"] {
        assert!(diagnostics.contains(code), "{diagnostics}");
    }
}

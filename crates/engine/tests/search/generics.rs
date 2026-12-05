use super::{Analysis, Fixture, assert_archived_program, observed_entries};
use rusty_unit_core::associated::MethodSignatures;
use rusty_unit_core::generic::{Catalog, GenericSignatures, ScalarArgument};
use rusty_unit_core::report::{SkipReport, SkipScope};
use rusty_unit_core::test_case::{Signatures, Structs, TestCase};
use rusty_unit_engine::search;
use std::fs;

const SOURCE: &str = include_str!("../../examples/generics/src/lib.rs");

#[test]
fn generic_search_saves_the_proven_type_and_verifies_the_archive() {
    let fixture = Fixture::new(SOURCE);
    let run = |name| {
        let mut config = fixture.config(name);
        config.samples = 8;
        search(config).unwrap()
    };
    let first = run("generic");
    let second = run("repeat");
    assert_eq!(first.schema_version, 5);
    assert_eq!(first.candidates, second.candidates);
    assert_eq!(first.archive, second.archive);
    assert_eq!(first.passed, first.candidates.len());
    assert_eq!(first.failed, 0);
    assert!(first.covered_blocks > 0);
    assert!(!first.archive.is_empty());

    let result = fixture.0.join("generic");
    let catalog: Catalog =
        serde_json::from_slice(&fs::read(result.join("generic.json")).unwrap()).unwrap();
    assert_eq!(catalog.schema_version, 1);
    assert_eq!(catalog.targets.len(), 1);
    assert_eq!(
        catalog.targets[0].instantiation.type_argument,
        ScalarArgument::I32
    );
    let diagnostics = fs::read_to_string(result.join("analysis.stderr")).unwrap();
    assert!(diagnostics.contains("measure::<bool>: trait obligations not proven"));
    let skips = fs::read(result.join("skipped.json")).unwrap();
    assert_eq!(
        skips,
        fs::read(fixture.0.join("repeat/skipped.json")).unwrap()
    );
    let skips: SkipReport = serde_json::from_slice(&skips).unwrap();
    assert!(skips.driver_report_available);
    assert!(!skips.items.iter().any(|item| item.path == "measure"));
    assert!(
        skips.items.iter().any(|item| {
            item.path == "measure::<bool>" && item.scope == SkipScope::Instantiation
        })
    );
    let bytes = fs::read(result.join("test-cases.json")).unwrap();
    assert_eq!(
        bytes,
        fs::read(fixture.0.join("repeat/test-cases.json")).unwrap()
    );
    let ir: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(ir["schema_version"], 5);
    let types: GenericSignatures = serde_json::from_value(ir["generics"].clone()).unwrap();
    let mir: Analysis =
        serde_json::from_slice(&fs::read(result.join("mir.json")).unwrap()).unwrap();
    let trace = fs::read_to_string(result.join("traces.txt")).unwrap();
    let entries = observed_entries(&trace, &mir);
    let archived_rust = fs::read_to_string(result.join("crate/src/lib.rs")).unwrap();
    let verification = fs::read_to_string(result.join("verification.stdout")).unwrap();
    let cases = ir["cases"].as_array().unwrap();
    assert_eq!(cases.len(), first.passed);
    for (candidate, case) in first.candidates.iter().zip(cases) {
        assert_eq!(candidate.type_argument, Some(ScalarArgument::I32));
        assert_eq!(entries[&candidate.id], ["measure"]);
        assert_eq!(case["id"], candidate.id);
        let program: TestCase = serde_json::from_value(case["program"].clone()).unwrap();
        let rust = program
            .render_with_catalogs(
                &Signatures::new(),
                &Structs::new(),
                &MethodSignatures::new(),
                &types,
            )
            .unwrap();
        assert!(rust.contains("crate::measure::<i32>("));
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
fn an_indirect_different_type_does_not_cover_the_generic_target() {
    let fixture = Fixture::new(&format!(
        "{SOURCE}\nimpl Measure for bool {{ fn value(self) -> i32 {{ i32::from(self) }} }}\n\
         pub fn incidental(_: i32) -> i32 {{ measure(true) }}"
    ));
    let mut config = fixture.config("incidental");
    config.samples = 1;
    let summary = search(config).unwrap();
    assert_eq!(summary.candidates[0].function, "incidental");
    assert_eq!(summary.schema_version, 2);
    let result = fixture.0.join("incidental");
    let mir: Analysis =
        serde_json::from_slice(&fs::read(result.join("mir.json")).unwrap()).unwrap();
    let trace = fs::read_to_string(result.join("traces.txt")).unwrap();
    assert_eq!(
        observed_entries(&trace, &mir)[&1],
        ["incidental", "measure"]
    );
    let ordinary = mir
        .functions
        .iter()
        .find(|f| f.name == "incidental")
        .unwrap();
    assert_eq!(
        summary.covered_blocks,
        ordinary.control_dependence.reachable_blocks.len()
    );
    assert!(summary.total_blocks > summary.covered_blocks);
}

#[test]
fn rustc_also_rejects_the_unsatisfied_instantiation() {
    let fixture = Fixture::new(&format!(
        "{SOURCE}\nfn rejected() {{ measure::<bool>(true); }}"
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
    assert!(
        diagnostics.contains("E0277") && diagnostics.contains("bool: Measure"),
        "{diagnostics}"
    );
}

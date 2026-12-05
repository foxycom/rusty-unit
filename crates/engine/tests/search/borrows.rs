use super::{Fixture, assert_archived_program, observed_entries};
use rusty_unit_core::associated::MethodSignatures;
use rusty_unit_core::test_case::{Signatures, Structs, TestCase};
use rusty_unit_engine::search;
use std::fs;

const SOURCE: &str = include_str!("../../examples/borrows/src/lib.rs");

#[test]
fn shared_and_mutable_reborrows_are_generated_measured_and_verified() {
    let fixture = Fixture::new(SOURCE);
    let run = |name| {
        let mut config = fixture.config(name);
        config.samples = 8;
        search(config).unwrap()
    };
    let first = run("borrows");
    let second = run("repeated");
    assert_eq!(first.schema_version, 4);
    assert_eq!(first.candidates, second.candidates);
    assert_eq!(first.archive, second.archive);
    assert_eq!(first.failed, 0);
    assert_eq!(first.passed, first.candidates.len());
    assert!(!first.archive.is_empty());

    let result = fixture.0.join("borrows");
    let bytes = fs::read(result.join("test-cases.json")).unwrap();
    assert_eq!(
        bytes,
        fs::read(fixture.0.join("repeated/test-cases.json")).unwrap()
    );
    let ir: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let catalog: serde_json::Value =
        serde_json::from_slice(&fs::read(result.join("associated.json")).unwrap()).unwrap();
    assert_eq!(ir["schema_version"], 4);
    assert_eq!(catalog["schema_version"], 2);
    let signatures: Signatures = serde_json::from_value(ir["signatures"].clone()).unwrap();
    let structs: Structs = serde_json::from_value(ir["structs"].clone()).unwrap();
    let methods: MethodSignatures = serde_json::from_value(ir["methods"].clone()).unwrap();
    let analysis = serde_json::from_slice(&fs::read(result.join("mir.json")).unwrap()).unwrap();
    let trace = fs::read_to_string(result.join("traces.txt")).unwrap();
    let entries = observed_entries(&trace, &analysis);
    let archived_rust = fs::read_to_string(result.join("crate/src/lib.rs")).unwrap();
    let verification = fs::read_to_string(result.join("verification.stdout")).unwrap();
    let expected = [
        "Point::new",
        "Point::new",
        "Point::compare",
        "Point::compare",
        "Point::update_from",
        "Point::compare",
        "Point::finish",
    ];
    let cases = ir["cases"].as_array().unwrap();
    assert_eq!(cases.len(), first.passed);
    for (candidate, case) in first.candidates.iter().zip(cases) {
        assert_eq!(candidate.call_sequence, expected);
        assert_eq!(candidate.arguments.len(), 2);
        assert_eq!(entries[&candidate.id], expected);
        assert_eq!(case["id"], candidate.id);
        let program: TestCase = serde_json::from_value(case["program"].clone()).unwrap();
        assert_eq!(program.schema_version, 4);
        let rust = program
            .render_with_methods(&signatures, &structs, &methods)
            .unwrap();
        assert!(rust.contains("= &*value_"), "{rust}");
        assert!(rust.contains("= &mut *value_"), "{rust}");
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
fn rustc_also_rejects_overlapping_dangling_and_consumed_borrows() {
    let fixture = Fixture::new(&format!(
        "{SOURCE}\n{}",
        r#"
fn overlap(_: &mut Point, _: &Point) {}

fn overlapping() {
    let mut point = Point::new(1);
    overlap(&mut point, &point);
}

fn dangling() {
    let loan;
    {
        let owner = Point::new(1);
        loan = &owner;
    }
    Point::compare(&Point::new(2), loan);
}

fn consumed() {
    let point = Point::new(1);
    Point::finish(point);
    Point::compare(&point, &Point::new(2));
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
    for code in ["E0502", "E0597", "E0382"] {
        assert!(diagnostics.contains(code), "{diagnostics}");
    }
}

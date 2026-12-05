use rusty_unit_engine::{Config, search};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fixture(PathBuf);
impl Fixture {
    fn new(source: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let parent = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../compiler/driver/target/engine-tests");
        fs::create_dir_all(&parent).unwrap();
        let root = parent.join(format!(
            "run with spaces-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("input")).unwrap();
        fs::create_dir(root.join("input/src")).unwrap();
        fs::write(root.join("input/Cargo.toml"), "[package]\nname=\"engine-fixture\"\nversion=\"0.0.0\"\nedition=\"2024\"\n[workspace]\n").unwrap();
        fs::write(root.join("input/src/lib.rs"), source).unwrap();
        Self(root)
    }
    fn config(&self, name: &str) -> Config {
        Config {
            input: self.0.join("input"),
            output: self.0.join(name),
            driver: PathBuf::from(env!("CARGO_BIN_EXE_rusty-unit"))
                .with_file_name("rusty-unit-driver"),
            seed: 42,
            samples: 64,
            timeout_seconds: 30,
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn real_search_is_reproducible_preserves_sources_and_rejects_panicking_tests() {
    let source = "pub fn classify(x:i32)->i32 { if x<0 {-1} else if x==0 {0} else {1} }\nfn may_panic(x:i32)->i32 { if x==0 {panic!(\"fixture panic\")} x }";
    let fixture = Fixture::new(source);
    let first = search(fixture.config("first")).unwrap();
    let second = search(fixture.config("second")).unwrap();
    assert_eq!(first.candidates, second.candidates);
    assert_eq!(first.archive, second.archive);
    assert_eq!(first.covered_blocks, second.covered_blocks);
    assert!(first.passed > 0 && first.failed > 0);
    assert!(!first.archive.is_empty() && first.archive.len() < first.candidates.len());
    assert!(first.covered_blocks <= first.total_blocks);
    assert!(
        !first
            .archive
            .iter()
            .any(|c| c.function == "may_panic" && c.arguments == [0])
    );
    assert_eq!(
        fs::read_to_string(fixture.0.join("input/src/lib.rs")).unwrap(),
        source
    );
    assert!(!fixture.0.join("input/target").exists());
    assert!(fixture.0.join("first/summary.json").is_file());
    let ir: serde_json::Value =
        serde_json::from_slice(&fs::read(fixture.0.join("first/test-cases.json")).unwrap())
            .unwrap();
    let signatures: rusty_unit_core::test_case::Signatures =
        serde_json::from_value(ir["signatures"].clone()).unwrap();
    for case in ir["cases"].as_array().unwrap() {
        let program: rusty_unit_core::test_case::TestCase =
            serde_json::from_value(case["program"].clone()).unwrap();
        program.validate(&signatures).unwrap();
    }
    assert!(!fixture.0.join("first/crate/src/rusty_monitor.rs").exists());
    assert!(
        search(fixture.config("first"))
            .unwrap_err()
            .contains("new directory")
    );
}

#[test]
fn unsupported_signatures_are_explicit_and_never_execute() {
    let fixture = Fixture::new("pub fn unsupported(x:&str)->bool { !x.is_empty() }");
    let error = search(fixture.config("unsupported")).err().unwrap();
    assert!(error.contains("no supported"), "{error}");
    assert!(!fixture.0.join("unsupported/execution.stdout").exists());
}

#[test]
fn timeout_stops_the_generated_test_process_group() {
    let fixture = Fixture::new(
        "pub fn slow(x:i32)->i32 { std::thread::sleep(std::time::Duration::from_secs(30)); x }",
    );
    let mut config = fixture.config("slow");
    config.samples = 1;
    config.timeout_seconds = 2;
    let started = std::time::Instant::now();
    let error = search(config).err().unwrap();
    assert!(error.contains("timeout"), "{error}");
    assert!(started.elapsed().as_secs() < 15);
}

#[test]
fn typed_return_value_chain_compiles_and_executes() {
    use rusty_unit_core::test_case::{
        Literal, Output, ScalarType as Ty, Signature, Signatures, Statement as S, TestCase,
        ValueId as V,
    };
    let signatures: Signatures = [
        (
            "identity".into(),
            Signature {
                parameters: vec![Ty::I32],
                output: Output::Value(Ty::I32),
            },
        ),
        (
            "positive".into(),
            Signature {
                parameters: vec![Ty::I32],
                output: Output::Value(Ty::Bool),
            },
        ),
        (
            "consume".into(),
            Signature {
                parameters: vec![Ty::Bool],
                output: Output::Unit,
            },
        ),
    ]
    .into();
    let program = TestCase {
        schema_version: 1,
        statements: vec![
            S::Literal {
                result: V(0),
                value: Literal::I32(7),
            },
            S::Call {
                function: "identity".into(),
                arguments: vec![V(0)],
                result: Some(V(1)),
            },
            S::Call {
                function: "positive".into(),
                arguments: vec![V(1)],
                result: Some(V(2)),
            },
            S::Call {
                function: "consume".into(),
                arguments: vec![V(2)],
                result: None,
            },
        ],
    };
    let source = format!(
        "fn identity(x:i32)->i32 {{x}}\nfn positive(x:i32)->bool {{x>0}}\nfn consume(x:bool) {{assert!(x);}}\n#[test] fn chain() {{ {} }}",
        program.render_rust(&signatures).unwrap()
    );
    let fixture = Fixture::new(&source);
    let output = std::process::Command::new("cargo")
        .args(["test", "--offline", "--lib"])
        .current_dir(fixture.0.join("input"))
        .env("RUSTUP_TOOLCHAIN", rusty_unit_engine::toolchain())
        .env("CARGO_TARGET_DIR", fixture.0.join("target"))
        .env("RUSTC_WRAPPER", "")
        .env("RUSTC_WORKSPACE_WRAPPER", "")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn native_search_constructs_public_structs_and_skips_private_fields() {
    use rusty_unit_core::test_case::{Signatures, Structs, TestCase};
    let source = "pub struct Point { pub x:i32, pub enabled:bool }\npub struct Hidden { pub x:i32, flag:bool }\npub fn take(point:Point)->i32 { if point.enabled {if point.x<0 {-1} else {1}} else {0} }\npub fn scalar(x:i32)->i32 {x}\npub fn hidden(value:Hidden)->i32 {value.x}";
    let fixture = Fixture::new(source);
    let summary = search(fixture.config("structs")).unwrap();
    assert_eq!(summary.schema_version, 2);
    assert_eq!(summary.failed, 0);
    assert!(summary.archive.iter().any(|case| case.function == "take"));
    assert!(summary.skipped.iter().any(|name| name.contains("Hidden")));
    assert!(summary.skipped.iter().any(|name| name == "hidden"));
    assert!(
        !summary
            .candidates
            .iter()
            .any(|case| case.function == "hidden")
    );
    let ir: serde_json::Value =
        serde_json::from_slice(&fs::read(fixture.0.join("structs/test-cases.json")).unwrap())
            .unwrap();
    assert_eq!(ir["schema_version"], 2);
    let signatures: Signatures = serde_json::from_value(ir["signatures"].clone()).unwrap();
    let structs: Structs = serde_json::from_value(ir["structs"].clone()).unwrap();
    assert!(!structs.contains_key("Hidden"));
    let mut constructed = false;
    for case in ir["cases"].as_array().unwrap() {
        let program: TestCase = serde_json::from_value(case["program"].clone()).unwrap();
        program
            .validate_with_structs(&signatures, &structs)
            .unwrap();
        constructed |= program.schema_version == 2;
    }
    assert!(constructed);
    let archived = fs::read_to_string(fixture.0.join("structs/crate/src/lib.rs")).unwrap();
    assert!(archived.contains("crate::Point {"));
    // Differential check: rustc must reject the same non-Copy reuse rejected
    // by the core validator. Mutate only this test-owned output copy.
    let invalid = archived.replacen(
        "let _ = crate::take(value_2);",
        "let _ = crate::take(value_2); let _ = crate::take(value_2);",
        1,
    );
    assert_ne!(invalid, archived);
    fs::write(fixture.0.join("structs/crate/src/lib.rs"), invalid).unwrap();
    let rejected = std::process::Command::new("cargo")
        .args(["check", "--offline", "--tests"])
        .current_dir(fixture.0.join("structs/crate"))
        .env("RUSTUP_TOOLCHAIN", rusty_unit_engine::toolchain())
        .env("CARGO_TARGET_DIR", fixture.0.join("move-check"))
        .env("RUSTC_WRAPPER", "")
        .env("RUSTC_WORKSPACE_WRAPPER", "")
        .output()
        .unwrap();
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("E0382"));
    assert_eq!(
        fs::read_to_string(fixture.0.join("input/src/lib.rs")).unwrap(),
        source
    );
}

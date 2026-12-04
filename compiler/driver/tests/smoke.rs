use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

const DRIVER: &str = env!("CARGO_BIN_EXE_rusty-unit-driver");
const RUSTC: &str = env!("RUSTY_UNIT_RUSTC");
const FLAGS: &str =
    "--cfg wrapper_smoke --check-cfg=cfg(wrapper_smoke) --check-cfg=cfg(intentional_error)";

struct ScratchCrate(PathBuf);

impl ScratchCrate {
    fn new() -> Self {
        Self::fixture("smoke", &["Cargo.toml", "src/lib.rs"])
    }

    fn hir() -> Self {
        Self::fixture(
            "hir",
            &[
                "Cargo.toml",
                "src/lib.rs",
                "src/nested.rs",
                "dependency/Cargo.toml",
                "dependency/src/lib.rs",
            ],
        )
    }

    fn fixture(name: &str, files: &[&str]) -> Self {
        static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
        let parent = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/smoke-tests");
        fs::create_dir_all(&parent).unwrap();
        let path = parent.join(format!(
            "crate with spaces-{}-{}",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name);
        for file in files {
            let destination = path.join(file);
            fs::create_dir_all(destination.parent().unwrap()).unwrap();
            fs::copy(fixture.join(file), destination).unwrap();
        }
        Self(path)
    }

    fn cargo(&self) -> Command {
        let mut command = Command::new(env!("CARGO"));
        command
            .current_dir(&self.0)
            .env("RUSTC", RUSTC)
            .env("RUSTC_WRAPPER", "")
            .env("RUSTC_WORKSPACE_WRAPPER", "")
            .env("RUSTDOC", Path::new(RUSTC).with_file_name("rustdoc"))
            .env("CARGO_TARGET_DIR", self.0.join("target"))
            .env("RUSTFLAGS", FLAGS)
            .env_remove("RU_HIR_OUTPUT")
            .env_remove("RU_HIR_REPORT")
            .env_remove("RU_MIR_OUTPUT")
            .env_remove("RU_INSTRUMENT")
            .env_remove("RU_CRATE_NAME")
            .env_remove("CARGO_ENCODED_RUSTFLAGS");
        command
    }
}

impl Drop for ScratchCrate {
    fn drop(&mut self) {
        // This directory was exclusively created by this test, never a user path.
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn successful(output: Output) -> Output {
    assert!(
        output.status.success(),
        "command failed: {}\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn driver() -> Command {
    let mut command = Command::new(DRIVER);
    // Cargo sets library search paths for tests. Do not let those hide a broken
    // runtime search path in a driver started directly by a user.
    command
        .env_remove("RU_HIR_OUTPUT")
        .env_remove("RU_HIR_REPORT")
        .env_remove("RU_MIR_OUTPUT")
        .env_remove("RU_INSTRUMENT")
        .env_remove("RU_CRATE_NAME")
        .env_remove("LD_LIBRARY_PATH")
        .env_remove("DYLD_LIBRARY_PATH")
        .env_remove("DYLD_FALLBACK_LIBRARY_PATH");
    command
}

#[test]
fn direct_probes_and_explicit_sysroots_match_rustc() {
    let scratch = ScratchCrate::new();
    for args in [
        vec![],
        vec!["--version", "--verbose"],
        vec!["--print=sysroot"],
    ] {
        let reference = successful(Command::new(RUSTC).args(&args).output().unwrap());
        let wrapped = successful(
            driver()
                .args(&args)
                .current_dir(&scratch.0)
                .output()
                .unwrap(),
        );
        assert_eq!(wrapped.stdout, reference.stdout);
    }

    // A non-default path makes an accidental override of --sysroot observable.
    let explicit = scratch.0.join("custom sysroot");
    let explicit = explicit.to_str().unwrap();
    for args in [
        vec![
            "--sysroot".into(),
            explicit.into(),
            "--print=sysroot".into(),
        ],
        vec![format!("--sysroot={explicit}"), "--print=sysroot".into()],
    ] {
        let reference = successful(Command::new(RUSTC).args(&args).output().unwrap());
        let wrapped = successful(driver().args(&args).output().unwrap());
        assert_eq!(wrapped.stdout, reference.stdout);
    }
}

#[test]
fn direct_compilation_preserves_emit_and_diagnostics() {
    let scratch = ScratchCrate::new();
    let args = [
        "--crate-name=smoke",
        "--crate-type=lib",
        "--edition=2024",
        "--emit=metadata",
        "--check-cfg=cfg(intentional_error)",
        "src/lib.rs",
    ];
    successful(
        driver()
            .args(args)
            .current_dir(&scratch.0)
            .output()
            .unwrap(),
    );
    assert!(scratch.0.join("libsmoke.rmeta").is_file());
    assert!(!scratch.0.join("smoke.mir").exists());

    let reference = Command::new(RUSTC)
        .args(args)
        .args(["--cfg", "intentional_error"])
        .current_dir(&scratch.0)
        .output()
        .unwrap();
    let wrapped = driver()
        .args(args)
        .args(["--cfg", "intentional_error"])
        .current_dir(&scratch.0)
        .output()
        .unwrap();
    assert_eq!(reference.status.code(), Some(1));
    assert_eq!(wrapped.status.code(), reference.status.code());
    assert_eq!(wrapped.stderr, reference.stderr);
}

#[test]
fn invalid_flags_fail_like_rustc_without_panicking() {
    let reference = Command::new(RUSTC)
        .arg("--not-a-rustc-option")
        .output()
        .unwrap();
    let wrapped = driver().arg("--not-a-rustc-option").output().unwrap();
    assert_eq!(reference.status.code(), Some(1));
    assert_eq!(wrapped.status.code(), reference.status.code());
    assert_eq!(wrapped.stderr, reference.stderr);
}

#[test]
fn response_file_preserves_explicit_sysroot() {
    let scratch = ScratchCrate::new();
    let sysroot = scratch.0.join("custom sysroot");
    let response_file = scratch.0.join("arguments with spaces.rsp");
    fs::write(
        &response_file,
        format!("--sysroot\n{}\n--print=sysroot\n", sysroot.display()),
    )
    .unwrap();
    let arg = format!("@{}", response_file.display());
    let reference = successful(Command::new(RUSTC).arg(&arg).output().unwrap());
    let wrapped = successful(driver().arg(&arg).output().unwrap());
    assert_eq!(wrapped.stdout, reference.stdout);
}

#[test]
fn cargo_builds_and_runs_tests_through_both_wrapper_modes() {
    let scratch = ScratchCrate::new();
    for wrapper in ["RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER"] {
        successful(
            scratch
                .cargo()
                .env(wrapper, DRIVER)
                .env("CARGO_TARGET_DIR", scratch.0.join(wrapper))
                .args(["test", "--offline", "--lib"])
                .output()
                .unwrap(),
        );
    }
}

fn hir_driver(scratch: &ScratchCrate) -> Command {
    let mut command = driver();
    command
        .current_dir(&scratch.0)
        .env("RU_HIR_OUTPUT", scratch.0.join("analysis/hir.json"))
        .env("RU_CRATE_NAME", "hir_fixture")
        .args([
            "--crate-name=hir_fixture",
            "--crate-type=lib",
            "--edition=2024",
            "--emit=metadata",
            "src/lib.rs",
        ]);
    command
}

fn assert_hir_contract(scratch: &ScratchCrate) {
    let mut actual: serde_json::Value =
        serde_json::from_slice(&fs::read(scratch.0.join("analysis/hir.json")).unwrap()).unwrap();
    for callable in actual["callables"].as_array_mut().unwrap() {
        let body = callable
            .as_object_mut()
            .unwrap()
            .values_mut()
            .next()
            .unwrap();
        let source = Path::new(body["src_file_path"].as_str().unwrap());
        assert!(source.is_absolute() && source.is_file());
        body["src_file_path"] = serde_json::json!(source.strip_prefix(&scratch.0).unwrap());
    }
    let expected: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/hir/expected.json")).unwrap();
    assert_eq!(actual, expected);
}

#[test]
fn hir_export_matches_legacy_json_and_overwrites_previous_output() {
    let scratch = ScratchCrate::hir();
    let output = successful(hir_driver(&scratch).output().unwrap());
    let diagnostics = String::from_utf8_lossy(&output.stderr);
    for skipped in [
        "unsafe_function",
        "async_function",
        "generic",
        "array",
        "external",
        "foreign_abi",
        "Tuple",
        "Unit",
    ] {
        assert!(
            diagnostics.contains(skipped),
            "missing skip diagnostic for {skipped}"
        );
    }
    assert_hir_contract(&scratch);
    assert!(scratch.0.join("libhir_fixture.rmeta").is_file());
    let first = fs::read(scratch.0.join("analysis/hir.json")).unwrap();
    successful(hir_driver(&scratch).output().unwrap());
    assert_eq!(
        first,
        fs::read(scratch.0.join("analysis/hir.json")).unwrap()
    );
}

#[test]
fn human_report_is_derived_from_the_same_hir_model() {
    let scratch = ScratchCrate::hir();
    let path = scratch.0.join("analysis/hir.txt");
    successful(
        hir_driver(&scratch)
            .env("RU_HIR_REPORT", &path)
            .output()
            .unwrap(),
    );
    assert_hir_contract(&scratch);
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        include_str!("fixtures/hir/expected.txt")
    );
    fs::remove_file(scratch.0.join("analysis/hir.json")).unwrap();
    successful(
        hir_driver(&scratch)
            .env_remove("RU_HIR_OUTPUT")
            .env("RU_HIR_REPORT", &path)
            .output()
            .unwrap(),
    );
    assert!(!scratch.0.join("analysis/hir.json").exists());
}

#[test]
fn mir_export_preserves_cfg_edges_and_marks_cdg_limits() {
    let scratch = ScratchCrate::fixture("mir", &["Cargo.toml", "src/lib.rs"]);
    let path = scratch.0.join("analysis/mir.json");
    successful(
        driver()
            .current_dir(&scratch.0)
            .env("RU_CRATE_NAME", "mir_fixture")
            .env("RU_MIR_OUTPUT", &path)
            .args([
                "--crate-name=mir_fixture",
                "--crate-type=lib",
                "--edition=2024",
                "--emit=metadata",
                "src/lib.rs",
            ])
            .output()
            .unwrap(),
    );
    let analysis: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(analysis["mir_stage"], "optimized_mir");
    let functions = analysis["functions"].as_array().unwrap();
    assert_eq!(functions.len(), 7);
    let function = |name| {
        functions
            .iter()
            .find(|function| function["name"] == name)
            .unwrap()
    };
    for function in functions {
        let count = function["blocks"].as_array().unwrap().len() as u64;
        for edge in function["edges"].as_array().unwrap() {
            assert!(edge["from"].as_u64().unwrap() < count);
            assert!(edge["to"].as_u64().unwrap() < count);
        }
    }
    assert!(
        !function("branch")["control_dependence"]["edges"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let choices = function("choose")["edges"].as_array().unwrap();
    assert!(choices.iter().any(|edge| edge["label"] == "otherwise"));
    assert!(
        function("loop_sum")["control_dependence"]["edges"]
            .as_array()
            .unwrap()
            .iter()
            .any(|edge| edge["controller"] == edge["dependent"])
    );
    assert!(
        function("divide")["blocks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|block| block["terminator_kind"] == "Assert")
    );
    let cleanup = function("cleanup");
    assert!(
        cleanup["edges"]
            .as_array()
            .unwrap()
            .iter()
            .any(|edge| edge["kind"] == "unwind")
    );
    for node in cleanup["control_dependence"]["reachable_blocks"]
        .as_array()
        .unwrap()
    {
        assert_eq!(
            cleanup["blocks"][node.as_u64().unwrap() as usize]["is_cleanup"],
            false
        );
    }
    for name in ["forever", "partial"] {
        assert_eq!(
            function(name)["control_dependence"]["status"],
            "unavailable_nonterminating_region"
        );
    }
}

#[test]
fn generated_smoke_tests_receive_real_mir_coverage_feedback() {
    let scratch = ScratchCrate::new();
    let crate_name = "rusty_unit_driver_smoke";
    // Analyze the unmodified library. Keep the two Cargo target directories
    // separate so Cargo cannot reuse a non-instrumented artifact later.
    successful(
        scratch
            .cargo()
            .env("RUSTC_WRAPPER", DRIVER)
            .env("RU_CRATE_NAME", crate_name)
            .env("RU_HIR_OUTPUT", scratch.0.join("hir.json"))
            .env("RU_MIR_OUTPUT", scratch.0.join("mir.json"))
            .args(["check", "--offline", "--lib"])
            .output()
            .unwrap(),
    );
    let hir: serde_json::Value =
        serde_json::from_slice(&fs::read(scratch.0.join("hir.json")).unwrap()).unwrap();
    let callable = hir["callables"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|value| value.get("Function"))
        .unwrap();
    assert_eq!(
        callable["params"][0]["ty"],
        serde_json::json!({"Prim": {"Int": "I32"}})
    );
    let name = callable["name"].as_str().unwrap();
    let mir: serde_json::Value =
        serde_json::from_slice(&fs::read(scratch.0.join("mir.json")).unwrap()).unwrap();
    let function = mir["functions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|value| value["name"] == name)
        .unwrap();
    let function_id = function["trace_id"].as_u64().unwrap();
    let expected: BTreeSet<_> = function["control_dependence"]["reachable_blocks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_u64().unwrap())
        .collect();

    // A deliberately tiny test-only generator, not a replacement for DynaMOSA.
    // Its callable and parameter type come from HIR; its i32 boundary pool is
    // fixed. Actual instrumented execution determines the observed coverage.
    let mut source = fs::read_to_string(scratch.0.join("src/lib.rs")).unwrap();
    source.push_str("\npub mod rusty_monitor;\n#[cfg(test)] mod rusty_tests {\n");
    for (index, value) in [-1, 0, 1].iter().enumerate() {
        source.push_str(&format!(
            "#[test] fn generated_{index}() {{ super::rusty_monitor::set_test_id({}); let _ = super::{name}({value}); }}\n",
            index + 1));
    }
    source.push_str("}\n");
    fs::write(scratch.0.join("src/lib.rs"), source).unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("runtime/monitor.rs"),
        scratch.0.join("src/rusty_monitor.rs"),
    )
    .unwrap();
    let trace = scratch.0.join("traces.txt");
    successful(
        scratch
            .cargo()
            .env("RUSTC_WRAPPER", DRIVER)
            .env("CARGO_TARGET_DIR", scratch.0.join("instrumented-target"))
            .env("RU_CRATE_NAME", crate_name)
            .env("RU_INSTRUMENT", "1")
            .env("RU_TRACE_FILE", &trace)
            .args(["test", "--offline", "--lib", "--", "--test-threads=1"])
            .output()
            .unwrap(),
    );
    let mut visited = BTreeSet::new();
    let mut per_test: [BTreeSet<u64>; 3] = Default::default();
    for line in fs::read_to_string(trace).unwrap().lines() {
        let fields: Vec<u64> = line
            .split_whitespace()
            .map(|field| field.parse().unwrap())
            .collect();
        assert_eq!(fields.len(), 3);
        let (test, function, block) = (fields[0], fields[1], fields[2]);
        if function == function_id && (1..=3).contains(&test) {
            visited.insert(block);
            per_test[test as usize - 1].insert(block);
        }
    }
    assert_eq!(
        visited, expected,
        "the generated boundary tests must cover all normal-flow blocks"
    );
    assert!(per_test.iter().all(|visited| !visited.is_empty()));
    assert_ne!(
        per_test[0], per_test[2],
        "different branches must produce different traces"
    );
    println!(
        "Smoke feedback: 3 generated tests; {}/{} normal-flow blocks covered",
        visited.len(),
        expected.len()
    );
}

#[test]
fn instrumentation_rejects_missing_runtime_and_mixed_analysis() {
    let scratch = ScratchCrate::new();
    let output = driver()
        .current_dir(&scratch.0)
        .env("RU_INSTRUMENT", "1")
        .env("RU_CRATE_NAME", "smoke")
        .args([
            "--crate-name=smoke",
            "--crate-type=lib",
            "--edition=2024",
            "src/lib.rs",
        ])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("requires the supplied runtime"));
    let output = driver()
        .arg("--version")
        .env("RU_INSTRUMENT", "1")
        .env("RU_CRATE_NAME", "smoke")
        .env("RU_MIR_OUTPUT", scratch.0.join("mir.json"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("separate builds"));
}

#[test]
fn cargo_hir_analysis_targets_only_the_selected_crate() {
    let scratch = ScratchCrate::hir();
    successful(
        scratch
            .cargo()
            .env("RUSTC_WRAPPER", DRIVER)
            .env("RU_HIR_OUTPUT", scratch.0.join("analysis/hir.json"))
            .env("RU_CRATE_NAME", "hir_fixture")
            .args(["check", "--offline", "--lib"])
            .output()
            .unwrap(),
    );
    assert_hir_contract(&scratch);
    fs::remove_file(scratch.0.join("analysis/hir.json")).unwrap();
    successful(
        hir_driver(&scratch)
            .env("RU_CRATE_NAME", "not_this_crate")
            .output()
            .unwrap(),
    );
    assert!(!scratch.0.join("analysis/hir.json").exists());
}

#[test]
fn hir_configuration_and_write_failures_are_reported() {
    let scratch = ScratchCrate::hir();
    let output = driver()
        .arg("--version")
        .env("RU_HIR_OUTPUT", scratch.0.join("hir.json"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("RU_CRATE_NAME"));

    let output = hir_driver(&scratch)
        .env("RU_HIR_OUTPUT", "relative.json")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("absolute"));

    let output = hir_driver(&scratch)
        .env("RU_HIR_OUTPUT", &scratch.0)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("could not write"));
}

#[test]
fn compilation_errors_and_test_harnesses_do_not_export_hir() {
    let scratch = ScratchCrate::new();
    let output = hir_driver(&scratch)
        .args(["--cfg", "intentional_error"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(!scratch.0.join("analysis/hir.json").exists());

    let scratch = ScratchCrate::hir();
    successful(hir_driver(&scratch).arg("--test").output().unwrap());
    assert!(!scratch.0.join("analysis/hir.json").exists());
}

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

#[path = "smoke/associated.rs"]
mod associated;
#[path = "smoke/generic.rs"]
mod generic;
#[path = "smoke/generic_methods.rs"]
mod generic_methods;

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
            .env_remove("RU_ASSOCIATED_OUTPUT")
            .env_remove("RU_GENERIC_OUTPUT")
            .env_remove("RU_SKIPPED_OUTPUT")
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
        .env_remove("RU_ASSOCIATED_OUTPUT")
        .env_remove("RU_GENERIC_OUTPUT")
        .env_remove("RU_SKIPPED_OUTPUT")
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
fn skip_report_is_available_without_other_analysis_outputs() {
    let scratch = ScratchCrate::hir();
    let path = scratch.0.join("analysis/skipped.json");
    successful(
        hir_driver(&scratch)
            .env_remove("RU_HIR_OUTPUT")
            .env("RU_SKIPPED_OUTPUT", &path)
            .output()
            .unwrap(),
    );
    let report: rusty_unit_core::report::SkipReport =
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert!(report.driver_report_available);
    assert_eq!(report.name, "hir_fixture");
    assert!(report.items.iter().any(|item| {
        item.path == "unsafe_function" && item.reason == "unsafe functions are not supported"
    }));
    assert!(!scratch.0.join("analysis/hir.json").exists());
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
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/core/src/distance.rs"),
        scratch.0.join("src/branch_distance.rs"),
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
        if line.starts_with("branch ") {
            continue;
        }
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
fn integer_match_arm_distances_follow_actual_instrumented_execution() {
    use rusty_unit_core::{feedback::parse_trace, mir_model::Analysis};

    let scratch = ScratchCrate::fixture("distance", &["Cargo.toml", "src/lib.rs"]);
    let mir_path = scratch.0.join("mir.json");
    successful(
        scratch
            .cargo()
            .env("RUSTC_WRAPPER", DRIVER)
            .env("RU_CRATE_NAME", "distance_fixture")
            .env("RU_MIR_OUTPUT", &mir_path)
            .args(["check", "--offline", "--lib"])
            .output()
            .unwrap(),
    );
    let analysis: Analysis = serde_json::from_slice(&fs::read(mir_path).unwrap()).unwrap();
    let function = |name| analysis.functions.iter().find(|f| f.name == name).unwrap();
    let signed = function("integer_match");
    let unsigned = function("unsigned_match");
    let arm_values: BTreeSet<_> = signed.match_arms.iter().map(|arm| arm.value).collect();
    assert_eq!(arm_values, BTreeSet::from([i32::MIN, -10, 5]));
    let source_block = signed.match_arms[0].block;
    assert_eq!(signed.blocks[source_block].terminator_kind, "SwitchInt");
    assert!(
        unsigned
            .blocks
            .iter()
            .any(|b| b.terminator_kind == "SwitchInt")
    );
    assert!(unsigned.match_arms.is_empty());

    let cases = [(i32::MIN, 1), (-10, 2), (5, 3), (20, 4), (i32::MAX, 5)];
    let source_path = scratch.0.join("src/lib.rs");
    let mut source = fs::read_to_string(&source_path).unwrap();
    source.push_str(
        "\npub mod rusty_monitor;\n#[cfg(test)] mod rusty_tests { #[test] fn generated() {\n",
    );
    for (index, (input, expected)) in cases.iter().enumerate() {
        let id = index + 1;
        source.push_str(&format!(
            "super::rusty_monitor::set_test_id({id}); assert_eq!(super::integer_match({input}), {expected}); assert_eq!(super::unsigned_match(5), 2);\n"
        ));
    }
    source.push_str("} }\n");
    fs::write(source_path, source).unwrap();
    for (from, to) in [
        ("runtime/monitor.rs", "rusty_monitor.rs"),
        ("../../crates/core/src/distance.rs", "branch_distance.rs"),
    ] {
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join(from),
            scratch.0.join("src").join(to),
        )
        .unwrap();
    }
    successful(
        scratch
            .cargo()
            .args(["test", "--offline", "--lib"])
            .output()
            .unwrap(),
    );
    let trace_path = scratch.0.join("trace.txt");
    successful(
        scratch
            .cargo()
            .env("RUSTC_WRAPPER", DRIVER)
            .env("CARGO_TARGET_DIR", scratch.0.join("instrumented"))
            .env("RU_CRATE_NAME", "distance_fixture")
            .env("RU_INSTRUMENT", "1")
            .env("RU_TRACE_FILE", &trace_path)
            .args(["test", "--offline", "--lib"])
            .output()
            .unwrap(),
    );
    let feedback = parse_trace(&fs::read_to_string(trace_path).unwrap()).unwrap();
    for (index, (input, _)) in cases.into_iter().enumerate() {
        let test = &feedback[&(index as u64 + 1)];
        assert!(test.branches.is_empty());
        assert_eq!(test.match_arms.len(), 1);
        assert!(test.visited[&unsigned.trace_id].contains(&unsigned.entry));
        let observed = &test.match_arms[&(signed.trace_id, source_block)];
        assert_eq!(observed.len(), 3);
        for arm in &signed.match_arms {
            assert_eq!(arm.block, source_block);
            let observation = observed
                .iter()
                .find(|entry| entry.target == arm.target)
                .unwrap();
            assert_eq!(observation.distance, u64::from(input.abs_diff(arm.value)));
            assert_eq!(
                test.visited[&signed.trace_id].contains(&arm.target),
                input == arm.value
            );
        }
    }
}

#[test]
fn branch_distances_and_fitness_follow_actual_instrumented_execution() {
    use rusty_unit_core::{
        distance::{Operator, int_distances},
        feedback::{BranchGoal, branch_fitness, parse_trace},
        mir_model::Analysis,
    };
    let scratch = ScratchCrate::fixture("distance", &["Cargo.toml", "src/lib.rs"]);
    successful(
        scratch
            .cargo()
            .env("RUSTC_WRAPPER", DRIVER)
            .env("RU_CRATE_NAME", "distance_fixture")
            .env("RU_MIR_OUTPUT", scratch.0.join("mir.json"))
            .args(["check", "--offline", "--lib"])
            .output()
            .unwrap(),
    );
    let analysis: Analysis =
        serde_json::from_slice(&fs::read(scratch.0.join("mir.json")).unwrap()).unwrap();
    let function = |name| analysis.functions.iter().find(|f| f.name == name).unwrap();
    let mut source = fs::read_to_string(scratch.0.join("src/lib.rs")).unwrap();
    source.push_str(
        "\npub mod rusty_monitor;\n#[cfg(test)] mod rusty_tests { #[test] fn generated() {\n",
    );
    let mut cases: Vec<(u64, &str, i128, i128)> = Vec::new();
    for (name, op) in [
        ("lt", Some(Operator::Lt)),
        ("le", Some(Operator::Le)),
        ("eq", Some(Operator::Eq)),
        ("ne", Some(Operator::Ne)),
        ("gt", Some(Operator::Gt)),
        ("ge", Some(Operator::Ge)),
        ("negated", None),
        ("snapshot", None),
        ("fallback", Some(Operator::Lt)),
    ] {
        for x in [i32::MIN, i32::MAX, 30, 11, 10, 9] {
            let id = cases.len() as u64 + 1;
            let expected = match name {
                "negated" => i32::from(x >= 10),
                "snapshot" => {
                    if x < 10 {
                        1000
                    } else {
                        -1000
                    }
                }
                "fallback" => i32::from(x < 10),
                _ => i32::from(op.unwrap().evaluate(i128::from(x), 10)),
            };
            source.push_str(&format!("super::rusty_monitor::set_test_id({id}); assert_eq!(super::{name}({x}), {expected});\n"));
            cases.push((id, name, i128::from(x), 10));
        }
    }
    // u32 operands must widen losslessly into the monitor's i128 operands.
    for x in [u32::MIN, u32::MAX, 30, 11, 10, 9] {
        let id = cases.len() as u64 + 1;
        source.push_str(&format!(
            "super::rusty_monitor::set_test_id({id}); assert_eq!(super::unsigned({x}), {});\n",
            i32::from(x < 10)
        ));
        cases.push((id, "unsigned", i128::from(x), 10));
    }
    for (x, y) in [(i32::MIN, i32::MAX), (i32::MAX, i32::MIN)] {
        let id = cases.len() as u64 + 1;
        source.push_str(&format!(
            "super::rusty_monitor::set_test_id({id}); assert_eq!(super::pair({x}, {y}), {});\n",
            i32::from(x < y)
        ));
        cases.push((id, "pair", i128::from(x), i128::from(y)));
    }
    for (x, y) in [(30, 0), (11, 0), (10, 0), (9, 0), (9, 5)] {
        let id = cases.len() as u64 + 1;
        source.push_str(&format!(
            "super::rusty_monitor::set_test_id({id}); assert_eq!(super::nested({x}, {y}), {});\n",
            if x >= 10 {
                3
            } else if y == 5 {
                1
            } else {
                2
            }
        ));
        cases.push((id, "nested", i128::from(x), i128::from(y)));
    }
    // The comparison is defined in the entry block but switched on after the
    // outer switch; feedback must stay precise across that block boundary.
    for (x, y) in [
        (i32::MIN, 1),
        (i32::MAX, 1),
        (30, -1),
        (11, 1),
        (10, 1),
        (9, 1),
        (9, -1),
    ] {
        let id = cases.len() as u64 + 1;
        let expected = if y > 0 { i32::from(x < 10) } else { -1 };
        source.push_str(&format!(
            "super::rusty_monitor::set_test_id({id}); assert_eq!(super::cross_block({x}, {y}), {expected});\n"
        ));
        cases.push((id, "cross_block", i128::from(x), i128::from(y)));
    }
    source.push_str("} }\n");
    fs::write(scratch.0.join("src/lib.rs"), source).unwrap();
    for (from, to) in [
        ("runtime/monitor.rs", "rusty_monitor.rs"),
        ("../../crates/core/src/distance.rs", "branch_distance.rs"),
    ] {
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join(from),
            scratch.0.join("src").join(to),
        )
        .unwrap();
    }
    // Baseline and instrumented runs execute the exact same assertion-based test.
    successful(
        scratch
            .cargo()
            .args(["test", "--offline", "--lib"])
            .output()
            .unwrap(),
    );
    successful(
        scratch
            .cargo()
            .env("RUSTC_WRAPPER", DRIVER)
            .env("CARGO_TARGET_DIR", scratch.0.join("instrumented"))
            .env("RU_CRATE_NAME", "distance_fixture")
            .env("RU_INSTRUMENT", "1")
            .env("RU_TRACE_FILE", scratch.0.join("trace.txt"))
            .args(["test", "--offline", "--lib"])
            .output()
            .unwrap(),
    );
    let tests = parse_trace(&fs::read_to_string(scratch.0.join("trace.txt")).unwrap()).unwrap();
    for &(id, name, x, right) in &cases {
        if name == "nested" || name == "cross_block" {
            continue;
        }
        let model = function(name);
        assert_eq!(model.branches.len(), 1, "expected one switch in {name}");
        let branch = &model.branches[0];
        let events = tests[&id]
            .branches
            .get(&(model.trace_id, branch.block))
            .unwrap();
        assert_eq!(events.len(), 1);
        let distances = events[0].distances;
        let operator = match branch.operator.as_deref().unwrap() {
            "eq" => Operator::Eq,
            "ne" => Operator::Ne,
            "lt" => Operator::Lt,
            "le" => Operator::Le,
            "gt" => Operator::Gt,
            "ge" => Operator::Ge,
            other => panic!("{other}"),
        };
        let expected = int_distances(
            operator,
            x,
            right,
            branch.negated,
            operator.evaluate(x, right) ^ branch.negated,
        );
        assert_eq!(
            distances, expected,
            "wrong captured operands in {name}({x})"
        );
    }
    let model = function("cross_block");
    assert_eq!(model.branches.len(), 2);
    let condition = model
        .branches
        .iter()
        .find(|branch| branch.operator.as_deref() == Some("lt"))
        .expect("cross_block must keep the comparison provenance");
    for &(id, _, x, y) in cases.iter().filter(|case| case.1 == "cross_block") {
        let observed = tests[&id].branches.get(&(model.trace_id, condition.block));
        if y <= 0 {
            // The outer switch routed around the condition; no feedback may be
            // invented for an unobserved switch.
            assert!(observed.is_none());
            continue;
        }
        let events = observed.unwrap();
        assert_eq!(events.len(), 1);
        let expected = int_distances(
            Operator::Lt,
            x,
            10,
            condition.negated,
            Operator::Lt.evaluate(x, 10) ^ condition.negated,
        );
        assert_eq!(
            events[0].distances, expected,
            "cross-block distance for cross_block({x}, {y})"
        );
        assert!(events[0].distances.precise);
    }
    let model = function("nested");
    assert_eq!(model.branches.len(), 2);
    let inner = model
        .branches
        .iter()
        .find(|b| b.operator.as_deref() == Some("eq"))
        .unwrap();
    let goal = BranchGoal {
        source: inner.block,
        outcome: true,
    };
    let fitness: Vec<_> = cases
        .iter()
        .filter(|case| case.1 == "nested")
        .map(|case| {
            branch_fitness(model, goal, &tests[&case.0])
                .expect("nested branch must have a fitness estimate")
        })
        .collect();
    assert_eq!(
        fitness.iter().map(|f| f.approach_level).collect::<Vec<_>>(),
        [1, 1, 1, 0, 0]
    );
    assert_eq!(
        fitness
            .iter()
            .map(|f| f.branch_distance)
            .collect::<Vec<_>>(),
        [21, 2, 1, 5, 0]
    );
    assert!(fitness.windows(2).all(|pair| pair[0].score > pair[1].score));
    assert_eq!(fitness.last().unwrap().score, 0.0);
    println!(
        "Branch fitness: {:?}",
        fitness
            .iter()
            .map(|f| (f.approach_level, f.branch_distance, f.score))
            .collect::<Vec<_>>()
    );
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

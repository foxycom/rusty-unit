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

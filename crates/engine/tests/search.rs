use rusty_unit_core::mir_model::Analysis;
use rusty_unit_engine::{Config, search};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

#[path = "search/crossover.rs"]
mod crossover;
#[path = "search/dynamosa.rs"]
mod dynamosa;
#[path = "search/evaluation.rs"]
mod evaluation;
#[path = "search/mutation.rs"]
mod mutation;
#[path = "search/seeding.rs"]
mod seeding;
#[path = "search/selection.rs"]
mod selection;

#[path = "search/borrows.rs"]
mod borrows;
#[path = "search/generic_methods.rs"]
mod generic_methods;
#[path = "search/generic_structs.rs"]
mod generic_structs;
#[path = "search/generics.rs"]
mod generics;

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

fn observed_entries<'a>(trace: &str, analysis: &'a Analysis) -> BTreeMap<u64, Vec<&'a str>> {
    let mut entry_calls = BTreeMap::<u64, Vec<&str>>::new();
    for line in trace.lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        let [test, function, block] = fields.as_slice() else {
            continue;
        };
        let (function, block) = (
            function.parse::<u64>().unwrap(),
            block.parse::<usize>().unwrap(),
        );
        let body = analysis
            .functions
            .iter()
            .find(|f| f.trace_id == function)
            .unwrap();
        assert!(
            body.blocks
                .iter()
                .any(|original| original.id == block && !original.is_cleanup)
        );
        if block == body.entry {
            entry_calls
                .entry(test.parse().unwrap())
                .or_default()
                .push(&body.name);
        }
    }
    entry_calls
}

fn assert_archived_program(archive: &str, program: &str) {
    // Rustfmt can wrap struct literals and call arguments and add trailing commas.
    let compact = |text: &str| {
        text.chars()
            .filter(|ch| !ch.is_whitespace())
            .collect::<String>()
            .replace(",}", "}")
            .replace(",)", ")")
    };
    assert!(compact(archive).contains(&compact(program)), "{program}");
}

#[test]
fn cli_uses_function_corpora_without_replacing_other_parsers() {
    let fixture = Fixture::new("pub fn a(_: &str) {} pub fn b(_: &str) {}");
    let corpus = fixture.0.join("corpus.json");
    let configured = serde_json::json!({"a": ["custom 1", "custom 2"]});
    fs::write(&corpus, serde_json::to_vec(&configured).unwrap()).unwrap();
    let output = fixture.0.join("custom");
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_rusty-unit"))
        .args(["search", "--crate"])
        .arg(fixture.0.join("input"))
        .arg("--output")
        .arg(&output)
        .args(["--seed", "1", "--samples", "4", "--parser-corpus"])
        .arg(&corpus)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(output.join("summary.json")).unwrap()).unwrap();
    let inputs: Vec<_> = report["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|case| case["string_argument"].as_str().unwrap())
        .collect();
    assert_eq!(inputs, ["custom 2", " ", "custom 1", "0"]);
    let saved: serde_json::Value =
        serde_json::from_slice(&fs::read(output.join("parser-corpus.json")).unwrap()).unwrap();
    assert_eq!(saved, configured);
}

#[test]
fn parser_expectations_keep_same_coverage_checks_and_report_mismatches() {
    let fixture = Fixture::new(
        "pub fn parse(input: &str) -> Result<(), ()> { if input.is_empty() { Err(()) } else { Ok(()) } }",
    );
    let corpus = fixture.0.join("checks.json");
    let run = |name, samples, checks: serde_json::Value| {
        fs::write(&corpus, serde_json::to_vec(&checks).unwrap()).unwrap();
        let output = fixture.0.join(name);
        let result = std::process::Command::new(env!("CARGO_BIN_EXE_rusty-unit"))
            .args(["search", "--crate"])
            .arg(fixture.0.join("input"))
            .arg("--output")
            .arg(&output)
            .args(["--samples", samples, "--parser-corpus"])
            .arg(&corpus)
            .output()
            .unwrap();
        (output, result)
    };
    let checks = serde_json::json!({"parse": [
        {"input": "1s", "expect": "ok"},
        {"input": "2s", "expect": "ok"},
        {"input": "", "expect": "err"}
    ]});
    let (output, result) = run("correct", "3", checks.clone());
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let archive = fs::read_to_string(output.join("generated-tests/src/lib.rs")).unwrap();
    assert_eq!(archive.matches("::core::result::Result::Ok").count(), 2);
    assert_eq!(archive.matches("::core::result::Result::Err").count(), 1);
    let replay = fs::read_to_string(output.join("verification.stdout")).unwrap();
    assert!(replay.contains("3 passed; 0 failed"));
    let import: serde_json::Value =
        serde_json::from_slice(&fs::read(output.join("archive-import.json")).unwrap()).unwrap();
    assert_eq!(import["schema_version"], 1);
    assert_eq!(import["package"], "engine-fixture");
    assert_eq!(import["manifest"], "Cargo.toml");
    assert_eq!(
        import["modules"]["src/lib.rs"],
        serde_json::json!({"behavior_checks": [1, 2, 3], "coverage_only": []})
    );

    let (output, result) = run("budget", "2", checks);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("provides 2"));
    assert!(!output.join("evaluations.json").exists());
    let (output, result) = run(
        "wrong",
        "1",
        serde_json::json!({"parse": [{"input": "", "expect": "ok"}]}),
    );
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("expected Ok"));
    assert!(output.join("evaluations.json").exists());
    assert!(!output.join("archive-import.json").exists());
    assert!(!output.join("summary.json").exists());
}

#[test]
fn parser_text_checks_require_standard_cow_and_compare_the_whole_payload() {
    let fixture = Fixture::new(
        r#"
use std::borrow::Cow;

pub fn unescape(input: &str) -> Result<Cow<'_, str>, ()> {
    if input.starts_with('!') {
        Err(())
    } else if input.contains("&amp;") {
        Ok(Cow::Owned(input.replace("&amp;", "&")))
    } else {
        Ok(Cow::Borrowed(input))
    }
}
pub fn bytes(input: &str) -> Result<Cow<'_, [u8]>, ()> { Ok(Cow::Borrowed(input.as_bytes())) }
"#,
    );
    let corpus = fixture.0.join("text.json");
    let run = |run_name, checks: serde_json::Value| {
        fs::write(&corpus, serde_json::to_vec(&checks).unwrap()).unwrap();
        let mut config = fixture.config(run_name);
        config.samples = 8;
        rusty_unit_engine::search_with_options(
            config,
            rusty_unit_engine::Algorithm::RandomSearch,
            rusty_unit_engine::SearchOptions {
                parser_corpus: Some(corpus.clone()),
                ..Default::default()
            },
        )
    };
    let checks = serde_json::json!({"unescape": [
        {"input": "a &amp; b", "expect": {"text": "a & b"}},
        {"input": "é\n", "expect": {"text": "é\n"}},
        {"input": "!", "expect": "err"}
    ]});
    let summary = run("correct-text", checks).unwrap();
    assert_eq!(summary.schema_version, 13);
    let output = fixture.0.join("correct-text");
    let replay = fs::read_to_string(output.join("verification.stdout")).unwrap();
    let checks: Vec<_> = summary
        .archive
        .iter()
        .filter(|case| case.expected_result.is_some() || case.expected_text.is_some())
        .collect();
    assert_eq!(checks.len(), 3);
    for case in checks {
        assert!(replay.contains(&format!("rusty_tests::case_{} ... ok", case.id)));
    }
    let wrong = serde_json::json!({"unescape": [
        {"input": "a &amp; b", "expect": {"text": "a &amp; b"}}
    ]});
    assert!(
        run("wrong-text", wrong)
            .unwrap_err()
            .contains("expected text")
    );
    assert!(!fixture.0.join("wrong-text/archive-import.json").exists());
    let bytes = serde_json::json!({"bytes": [{"input": "a", "expect": {"text": "a"}}]});
    assert!(
        run("bytes", bytes)
            .unwrap_err()
            .contains("must return Result<Cow<str>, _>")
    );
    assert!(!fixture.0.join("bytes/evaluations.json").exists());
}

#[test]
fn board_sequence_search_varies_positions_and_call_order_without_inventing_expectations() {
    let fixture = Fixture::new(
        r#"
pub enum Player { First }
pub enum Error { Occupied }
pub struct Board { cells: [[bool; 3]; 3] }
impl Board {
    pub fn new() -> Result<Self, core::convert::Infallible> {
        Ok(Self { cells: [[false; 3]; 3] })
    }
    pub fn put(&mut self, row: usize, column: usize) -> Result<(), Error> {
        if self.cells[row][column] { return Err(Error::Occupied); }
        self.cells[row][column] = true;
        Ok(())
    }
    pub fn get(&self, row: usize, column: usize) -> Option<Player> {
        self.cells[row][column].then_some(Player::First)
    }
}
"#,
    );
    let corpus = fixture.0.join("board.json");
    let run = |name, played_occupied| {
        fs::write(
            &corpus,
            serde_json::to_vec(&serde_json::json!({
                "constructor": "Board::new", "put": "Board::put", "get": "Board::get",
                "expect": {"untouched_occupied": false, "played_occupied": played_occupied}
            }))
            .unwrap(),
        )
        .unwrap();
        let mut config = fixture.config(name);
        config.samples = 9;
        rusty_unit_engine::search_with_options(
            config,
            rusty_unit_engine::Algorithm::DynaMosa,
            rusty_unit_engine::SearchOptions {
                board_sequences: Some(corpus.clone()),
                ..Default::default()
            },
        )
    };
    let result = run("board", true).unwrap();
    let repeat = run("repeat-board", true).unwrap();
    assert_eq!(result.schema_version, 16);
    assert_eq!(result.candidates, repeat.candidates);
    assert_eq!(result.archive, result.candidates);
    let mut positions = std::collections::BTreeSet::new();
    let mut orders = std::collections::BTreeSet::new();
    for candidate in &result.archive {
        use rusty_unit_core::test_case::BoardStep;
        let steps = candidate.board_steps.as_ref().unwrap();
        let position = steps
            .iter()
            .find_map(|step| match *step {
                BoardStep::Put { row, column } => Some((row, column)),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            steps[0],
            BoardStep::Read {
                row: position.0,
                column: position.1,
                occupied: false
            }
        );
        assert!(steps.contains(&BoardStep::Read {
            row: position.0,
            column: position.1,
            occupied: true
        }));
        positions.insert(position);
        orders.insert(&candidate.call_sequence);
    }
    assert_eq!(positions.len(), 9);
    assert_eq!(orders.len(), 3);
    let output = fixture.0.join("board");
    let replay = fs::read_to_string(output.join("verification.stdout")).unwrap();
    assert!(replay.contains("9 passed; 0 failed"));
    let error = run("wrong-board", false).unwrap_err();
    assert!(error.contains("board sequence case_"), "{error}");
    assert!(!fixture.0.join("wrong-board/archive-import.json").exists());
}

#[test]
fn repeated_move_checks_use_a_public_reexport_and_verify_the_exact_error() {
    let fixture = Fixture::new(
        r#"
#![no_std]

pub mod board {
    pub use implementation::{Error, Game};
    mod implementation {
        pub enum Error { Occupied, Other }
        pub struct Game { cells: [[bool; 3]; 3] }
        impl Game {
            pub fn new() -> Result<Self, core::convert::Infallible> {
                Ok(Self { cells: [[false; 3]; 3] })
            }
            pub fn put(&mut self, row: usize, column: usize) -> Result<(), Error> {
                let cell = &mut self.cells[row][column];
                if *cell { return Err(Error::Occupied); }
                *cell = true;
                Ok(())
            }
        }
    }
}
"#,
    );
    let corpus = fixture.0.join("moves.json");
    let run = |name, row, expected| {
        fs::write(
            &corpus,
            serde_json::to_vec(&serde_json::json!({
                "constructor": "board::Game::new", "method": "board::Game::put",
                "cases": [{"row": row, "column": 1, "error_variant": expected}]
            }))
            .unwrap(),
        )
        .unwrap();
        let mut config = fixture.config(name);
        config.samples = 1;
        rusty_unit_engine::search_with_options(
            config,
            rusty_unit_engine::Algorithm::DynaMosa,
            rusty_unit_engine::SearchOptions {
                repeated_move_checks: Some(corpus.clone()),
                ..Default::default()
            },
        )
    };
    let summary = run("right", 1, "Occupied").unwrap();
    assert_eq!(summary.schema_version, 15);
    assert_eq!(summary.archive.len(), 1);
    assert_eq!(
        summary.archive[0].call_sequence,
        ["board::Game::new", "board::Game::put", "board::Game::put"]
    );
    assert_eq!(
        summary.archive[0].expected_variant.as_deref(),
        Some("Occupied")
    );
    let output = fixture.0.join("right");
    let source = fs::read_to_string(output.join("generated-tests/src/lib.rs")).unwrap();
    assert_eq!(source.matches("crate::board::Game::put").count(), 2);
    assert!(source.contains("crate::board::Error::Occupied"));
    let replay = fs::read_to_string(output.join("verification.stdout")).unwrap();
    assert!(replay.contains("rusty_tests::case_1 ... ok"));
    let error = run("wrong", 1, "Other").unwrap_err();
    assert!(error.contains("expected variant Other"), "{error}");
    assert!(!fixture.0.join("wrong/archive-import.json").exists());
    assert!(
        run("invalid-position", 3, "Occupied")
            .unwrap_err()
            .contains("0..=2")
    );
    assert!(!fixture.0.join("invalid-position/evaluations.json").exists());
}

#[test]
fn generic_encoder_round_trip_replays_and_produces_read_only_import_preview() {
    let source = r#"
use std::borrow::Cow;
pub fn encode<'a>(input: impl Into<Cow<'a, str>>) -> Cow<'a, str> {
    Cow::Owned(input.into().replace('&', "&amp;"))
}
pub fn decode(input: &str) -> Result<Cow<'_, str>, ()> {
    Ok(Cow::Owned(input.replace("&amp;", "&")))
}
pub fn wrong(_: &str) -> Result<Cow<'_, str>, ()> { Ok(Cow::Borrowed("")) }
"#;
    let fixture = Fixture::new(source);
    let corpus = fixture.0.join("round-trip.json");
    let run = |run_name, decoder| {
        fs::write(
            &corpus,
            serde_json::to_vec(&serde_json::json!({"encode": [
                {"input": "a & b", "expect": {"round_trip": decoder}}
            ]}))
            .unwrap(),
        )
        .unwrap();
        let mut config = fixture.config(run_name);
        config.samples = 9;
        rusty_unit_engine::search_with_options(
            config,
            rusty_unit_engine::Algorithm::DynaMosa,
            rusty_unit_engine::SearchOptions {
                parser_corpus: Some(corpus.clone()),
                ..Default::default()
            },
        )
    };
    let summary = run("correct-round-trip", "decode").unwrap();
    assert_eq!(summary.schema_version, 14);
    let check = summary
        .archive
        .iter()
        .find(|case| case.round_trip_decoder.is_some())
        .unwrap();
    assert_eq!(check.call_sequence, ["encode", "decode"]);
    let archive = fixture.0.join("correct-round-trip");
    let replay = fs::read_to_string(archive.join("verification.stdout")).unwrap();
    assert!(replay.contains(&format!("rusty_tests::case_{} ... ok", check.id)));
    let generated = fs::read_to_string(archive.join("generated-tests/src/lib.rs")).unwrap();
    assert!(generated.contains("crate::decode(crate::encode("));

    let preview = |archive: &std::path::Path| {
        std::process::Command::new(env!("CARGO_BIN_EXE_rusty-unit"))
            .arg("import-preview")
            .arg("--archive")
            .arg(archive)
            .arg("--crate")
            .arg(fixture.0.join("input"))
            .output()
            .unwrap()
    };
    let preview_result = preview(&archive);
    assert!(
        preview_result.status.success(),
        "{}",
        String::from_utf8_lossy(&preview_result.stderr)
    );
    let preview_json: serde_json::Value = serde_json::from_slice(&preview_result.stdout).unwrap();
    let input = fixture.0.join("input/src/lib.rs");
    assert_eq!(
        preview_json["modules"][0]["destination"],
        serde_json::json!(input.canonicalize().unwrap())
    );
    assert_eq!(preview_json["modules"][0]["behavior_checks"], 1);
    assert_eq!(preview_json["modules"][0]["existing_test_module"], false);
    assert_eq!(preview_json["replay"][0], "cargo");
    assert_eq!(fs::read_to_string(&input).unwrap(), source);
    let workspace = fixture.0.join("input");
    let patch = rusty_unit_engine::preview_archive_patch(&archive, &workspace).unwrap();
    assert!(patch.contains("+++ \"b/src/lib.rs\""));
    assert!(patch.contains("+mod rusty_tests {"));
    assert_eq!(fs::read_to_string(&input).unwrap(), source);
    fs::write(&input, format!("{source}\n{generated}")).unwrap();
    assert!(
        rusty_unit_engine::preview_archive_patch(&archive, &workspace)
            .err()
            .unwrap()
            .contains("existing rusty_tests module")
    );
    fs::write(&input, source).unwrap();

    let manifest = archive.join("archive-import.json");
    let mut invalid: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    invalid["modules"] =
        serde_json::json!({"../src/lib.rs": {"behavior_checks": [1], "coverage_only": []}});
    fs::write(&manifest, serde_json::to_vec(&invalid).unwrap()).unwrap();
    let rejected = preview(&archive);
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("workspace-relative"));

    let error = run("wrong-round-trip", "wrong").unwrap_err();
    assert!(error.contains("round trip through wrong"), "{error}");
    assert!(
        !fixture
            .0
            .join("wrong-round-trip/archive-import.json")
            .exists()
    );
}

#[test]
fn parser_duration_checks_compare_exact_payloads_and_require_the_standard_type() {
    let fixture = Fixture::new(
        r#"
pub fn parse(input: &str) -> Result<std::time::Duration, Error> {
    if input.is_empty() { Err(Error) } else { Ok(std::time::Duration::new(1, 500_000_000)) }
}
pub struct Error;
pub struct Duration;
pub fn lookalike(_: &str) -> Result<Duration, Error> { Ok(Duration) }
"#,
    );
    let corpus = fixture.0.join("durations.json");
    let run = |name, samples, checks: serde_json::Value| {
        fs::write(&corpus, serde_json::to_vec(&checks).unwrap()).unwrap();
        let output = fixture.0.join(name);
        let result = std::process::Command::new(env!("CARGO_BIN_EXE_rusty-unit"))
            .args(["search", "--crate"])
            .arg(fixture.0.join("input"))
            .arg("--output")
            .arg(&output)
            .args(["--samples", samples, "--parser-corpus"])
            .arg(&corpus)
            .output()
            .unwrap();
        (output, result)
    };
    let (output, result) = run(
        "correct-duration",
        "8",
        serde_json::json!({"parse": [
            {"input": "1.5s", "expect": {"duration": {"seconds": 1, "nanoseconds": 500_000_000}}},
            {"input": "", "expect": "err"},
            {"input": "legacy", "expect": "ok"}
        ]}),
    );
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let ir: serde_json::Value =
        serde_json::from_slice(&fs::read(output.join("test-cases.json")).unwrap()).unwrap();
    assert_eq!(ir["schema_version"], 10);
    let archive = fs::read_to_string(output.join("generated-tests/src/lib.rs")).unwrap();
    assert!(archive.contains("::core::time::Duration::new(1_u64, 500000000_u32)"));
    let replay = fs::read_to_string(output.join("verification.stdout")).unwrap();
    assert!(replay.contains("rusty_tests::case_2 ... ok"));
    assert!(replay.contains("rusty_tests::case_4 ... ok"));
    assert!(replay.contains("rusty_tests::case_6 ... ok"));

    let (output, result) = run(
        "wrong-duration",
        "2",
        serde_json::json!({"parse": [
            {"input": "1.5s", "expect": {"duration": {"seconds": 1, "nanoseconds": 500_000_001}}}
        ]}),
    );
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("case_2"));
    let execution = fs::read_to_string(output.join("execution.stdout")).unwrap();
    assert!(execution.contains("unexpected duration"), "{execution}");
    assert!(!output.join("summary.json").exists());
    assert!(!output.join("generated-tests").exists());

    let (_, result) = run(
        "lookalike-duration",
        "2",
        serde_json::json!({"lookalike": [
            {"input": "1.5s", "expect": {"duration": {"seconds": 1, "nanoseconds": 500_000_000}}}
        ]}),
    );
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("must return Result<Duration, _>"));

    let (output, result) = run(
        "overflowing-nanos",
        "2",
        serde_json::json!({"parse": [
            {"input": "1.5s", "expect": {"duration": {"seconds": 1, "nanoseconds": 1_000_000_000}}}
        ]}),
    );
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("nanoseconds must be less"));
    assert!(!output.join("execution.stdout").exists());
}

#[test]
fn cli_selects_workspace_library_with_a_local_same_name_dependency() {
    let fixture = Fixture::new("");
    let input = fixture.0.join("input");
    let app = input.join("app");
    let support = input.join("support");
    for package in [&app, &support] {
        fs::create_dir_all(package.join("src")).unwrap();
    }
    let root_manifest = "[workspace]\nmembers = [\"app\", \"support\"]\ndefault-members = [\"support\"]\nresolver = \"3\"\n";
    fs::write(input.join("Cargo.toml"), root_manifest).unwrap();
    fs::write(
        app.join("Cargo.toml"),
        r#"
[package]
name = "app-fixture"
version = "0.1.0"
edition = "2024"
[lib]
name = "shared_name"
[features]
selected = []
[dependencies]
support = { package = "support-fixture", path = "../support" }
"#,
    )
    .unwrap();
    fs::write(
        support.join("Cargo.toml"),
        r#"
[package]
name = "support-fixture"
version = "0.1.0"
edition = "2024"
[lib]
name = "shared_name"
"#,
    )
    .unwrap();
    let app_source = r#"
#[cfg(not(feature = "selected"))]
compile_error!("selection must preserve the member's feature");
pub fn target(x: i32) -> i32 { support::helper(x) }
"#;
    let support_source = "pub fn helper(x: i32) -> i32 { x.saturating_add(1) }";
    fs::write(app.join("src/lib.rs"), app_source).unwrap();
    fs::write(support.join("src/lib.rs"), support_source).unwrap();

    let output = fixture.0.join("workspace");
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_rusty-unit"))
        .args(["search", "--crate"])
        .arg(&input)
        .arg("--output")
        .arg(&output)
        .args([
            "--package",
            "app-fixture",
            "--features",
            "selected",
            "--samples",
            "1",
        ])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let analysis: Analysis =
        serde_json::from_slice(&fs::read(output.join("mir.json")).unwrap()).unwrap();
    assert_eq!(analysis.name, "shared_name");
    assert_eq!(
        analysis
            .functions
            .iter()
            .map(|body| body.name.as_str())
            .collect::<Vec<_>>(),
        ["target"]
    );
    assert!(output.join("generated-tests/app/src/lib.rs").exists());
    assert!(!output.join("crate/support/src/rusty_monitor.rs").exists());
    assert_eq!(
        fs::read_to_string(output.join("crate/support/src/lib.rs")).unwrap(),
        support_source
    );
    let replay = fs::read_to_string(output.join("verification.stdout")).unwrap();
    assert!(replay.contains("rusty_tests::case_1 ... ok"));
    assert_eq!(
        fs::read_to_string(app.join("src/lib.rs")).unwrap(),
        app_source
    );
    assert_eq!(
        fs::read_to_string(input.join("Cargo.toml")).unwrap(),
        root_manifest
    );
    assert!(!input.join("Cargo.lock").exists());
    assert!(!input.join("target").exists());
}

#[test]
fn workspace_does_not_follow_absolute_path_dependencies_outside_copy() {
    let fixture = Fixture::new("pub fn target(x: i32) -> i32 { dep::helper(x) }");
    let external = fixture.0.join("external");
    fs::create_dir_all(external.join("src")).unwrap();
    fs::write(
        external.join("Cargo.toml"),
        "[workspace]\n[package]\nname = \"dep\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    fs::write(
        external.join("src/lib.rs"),
        "pub fn helper(x: i32) -> i32 { x }",
    )
    .unwrap();
    let path = fixture.0.join("input/Cargo.toml");
    let mut manifest = fs::read_to_string(&path).unwrap();
    manifest.push_str(&format!(
        "\n[dependencies]\ndep = {{ path = {:?} }}\n",
        external
    ));
    fs::write(path, manifest).unwrap();
    let error = search(fixture.config("outside")).unwrap_err();
    assert!(
        error.contains("path dependency must be inside the copied workspace"),
        "{error}"
    );
    assert!(!fixture.0.join("outside/analysis.stdout").exists());
    assert!(!external.join("target").exists());
}

#[test]
fn nested_parser_with_opaque_result_generates_and_replays_string_tests() {
    let fixture = Fixture::new(
        r#"
#![deny(missing_docs)]
//! Fixture with documentation required for exported items.
mod parser;
mod inaccessible {
    mod private {
        pub fn parse(_: &str) -> Result<(), ()> { Ok(()) }
    }
}
"#,
    );
    let source = r#"
/// Possible parser failures.
pub enum ParseError {
    /// The input did not match.
    Invalid,
}
/// Parses the fixture's accepted inputs.
pub fn parse(input: &str) -> Result<usize, ParseError> {
    if input == "\"quoted\"" {
        Ok(std::hint::black_box(1))
    } else if input == "é" {
        Ok(std::hint::black_box(2))
    } else {
        Err(std::hint::black_box(ParseError::Invalid))
    }
}
"#;
    let input = fixture.0.join("input/src/parser.rs");
    fs::write(&input, source).unwrap();
    let mut config = fixture.config("parser");
    config.samples = 32;
    let output = config.output.clone();
    let summary =
        rusty_unit_engine::search_with_algorithm(config, rusty_unit_engine::Algorithm::DynaMosa)
            .unwrap();
    assert_eq!(summary.schema_version, 8);
    assert_eq!(summary.passed, 32);
    assert_eq!(summary.failed, 0);
    let report: rusty_unit_core::report::SkipReport =
        serde_json::from_slice(&fs::read(output.join("skipped.json")).unwrap()).unwrap();
    assert!(!report.items.iter().any(|item| item.path == "parser::parse"));
    assert!(summary.candidates.iter().all(|candidate| {
        candidate.function == "parser::parse"
            && candidate.arguments.is_empty()
            && candidate.string_argument.is_some()
            && candidate.parent_id.is_none()
    }));
    let cases: serde_json::Value =
        serde_json::from_slice(&fs::read(output.join("test-cases.json")).unwrap()).unwrap();
    assert_eq!(cases["schema_version"], 8);
    for (saved, candidate) in cases["cases"]
        .as_array()
        .unwrap()
        .iter()
        .zip(&summary.candidates)
    {
        let program: rusty_unit_core::test_case::TestCase =
            serde_json::from_value(saved["program"].clone()).unwrap();
        let rusty_unit_core::test_case::Statement::StringLiteral { value, .. } =
            &program.statements[0]
        else {
            panic!("expected a string literal");
        };
        assert_eq!(Some(value.as_str()), candidate.string_argument.as_deref());
    }

    let analysis: Analysis =
        serde_json::from_slice(&fs::read(output.join("mir.json")).unwrap()).unwrap();
    assert_eq!(
        analysis.string_targets.into_iter().collect::<Vec<_>>(),
        ["parser::parse"]
    );
    let archived = fs::read_to_string(output.join("generated-tests/src/parser.rs")).unwrap();
    assert!(archived.contains(r#""\"quoted\"""#));
    assert!(archived.contains("\"é\""));
    assert!(archived.contains("let _ = crate::parser::parse(value_0);"));
    let replay = fs::read_to_string(output.join("verification.stdout")).unwrap();
    assert!(summary.archive.len() >= 3);
    for candidate in summary.archive {
        assert!(replay.contains(&format!(
            "parser::rusty_tests::case_{} ... ok",
            candidate.id
        )));
    }
    assert_eq!(fs::read_to_string(input).unwrap(), source);
}

#[test]
fn module_qualified_unit_enum_and_integer_generate_and_replay() {
    use rusty_unit_core::test_case::{Signatures, Statement, TestCase};

    let fixture = Fixture::new(
        r#"
#![no_std]
#[cfg(test)]
extern crate std;

mod calendar {
    pub enum Month { January = 1, February = 2, March = 3 }
}
pub use calendar::Month;
pub mod util;
"#,
    );
    let source = r#"
pub const fn days(month: crate::Month, year: i32) -> u8 {
    match month {
        crate::Month::January => 31,
        crate::Month::February if year % 4 == 0 => 29,
        crate::Month::February => 28,
        crate::Month::March => 31,
    }
}
pub enum Data { Record(u8) }
pub fn unsupported(value: Data, _: i32) -> u8 {
    let Data::Record(value) = value;
    value
}
"#;
    let input = fixture.0.join("input/src/util.rs");
    fs::write(&input, source).unwrap();
    let config = fixture.config("enums");
    let output = config.output.clone();
    let summary = search(config).unwrap();
    assert_eq!(summary.schema_version, 11);
    assert_eq!(summary.passed, summary.candidates.len());
    assert!(summary.covered_blocks > 0);
    assert!(
        summary
            .candidates
            .iter()
            .all(|case| case.function == "util::days")
    );
    let ir: serde_json::Value =
        serde_json::from_slice(&fs::read(output.join("test-cases.json")).unwrap()).unwrap();
    let signatures: Signatures = serde_json::from_value(ir["signatures"].clone()).unwrap();
    let mut variants = std::collections::BTreeSet::new();
    for (saved, candidate) in ir["cases"]
        .as_array()
        .unwrap()
        .iter()
        .zip(&summary.candidates)
    {
        let mut program: TestCase = serde_json::from_value(saved["program"].clone()).unwrap();
        program.validate(&signatures).unwrap();
        let Statement::EnumVariant { ty, variant, .. } = &program.statements[0] else {
            panic!("expected an enum variant");
        };
        assert_eq!(ty.path, "calendar::Month");
        assert_eq!(*variant as i32, candidate.arguments[0]);
        variants.insert(ty.variants[*variant].clone());
        program.schema_version = 10;
        assert!(program.validate(&signatures).is_err());
    }
    assert_eq!(variants.len(), 3);
    let replay = fs::read_to_string(output.join("verification.stdout")).unwrap();
    for case in &summary.archive {
        assert!(replay.contains(&format!("util::rusty_tests::case_{} ... ok", case.id)));
    }
    let archived = fs::read_to_string(output.join("generated-tests/src/util.rs")).unwrap();
    assert!(archived.contains("crate::calendar::Month::"));
    assert!(!archived.contains("rusty_monitor"));
    assert_eq!(fs::read_to_string(input).unwrap(), source);
}

#[test]
fn enum_method_checks_pin_inputs_and_replay_explicit_results() {
    let fixture = Fixture::new(
        r#"
mod calendar {
    pub enum Month { February, March }
    impl Month {
        pub const fn length(self, year: i32) -> u8 {
            match self {
                Self::February if year == 2024 => 29,
                Self::February => 28,
                Self::March => 31,
            }
        }
        pub fn static_call(month: Self, year: i32) -> u8 { month.length(year) }
        pub fn borrowed(&self, _: i32) -> u8 { 0 }
    }
}
"#,
    );
    let name = "calendar::Month::length";
    let checks_file = fixture.0.join("checks.json");
    let run = |run_name, checks: serde_json::Value, samples, algorithm| {
        fs::write(&checks_file, serde_json::to_vec(&checks).unwrap()).unwrap();
        let mut config = fixture.config(run_name);
        config.samples = samples;
        rusty_unit_engine::search_with_options(
            config,
            algorithm,
            rusty_unit_engine::SearchOptions {
                enum_method_checks: Some(checks_file.clone()),
                ..Default::default()
            },
        )
    };
    use rusty_unit_engine::Algorithm;
    let checks = serde_json::json!({name: [
        {"variant": "February", "argument": 2023, "expect": 28},
        {"variant": "February", "argument": 2024, "expect": 29},
        {"variant": "February", "argument": 2024, "expect": 29}
    ]});
    for (run_name, algorithm) in [
        ("guided", Algorithm::DynaMosa),
        ("structural", Algorithm::StructuralMutation),
        ("crossover", Algorithm::Crossover),
        ("scalar", Algorithm::ScalarMutation),
    ] {
        let summary = run(run_name, checks.clone(), 9, algorithm).unwrap();
        assert_eq!(summary.schema_version, 12);
        assert_eq!(summary.passed, 9);
        assert!(summary.candidates.iter().all(|case| {
            case.function == name
                && case.parent_id.is_none_or(|parent| parent > 3)
                && case.donor_id.is_none_or(|donor| donor > 3)
        }));
        let expected = summary
            .archive
            .iter()
            .filter_map(|case| {
                case.expected_u8
                    .map(|value| (case.arguments.clone(), value))
            })
            .collect::<Vec<_>>();
        assert_eq!(
            expected,
            [
                (vec![0, 2023], 28),
                (vec![0, 2024], 29),
                (vec![0, 2024], 29)
            ]
        );
        let output = fixture.0.join(run_name);
        let manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(output.join("archive-import.json")).unwrap()).unwrap();
        assert_eq!(
            manifest["modules"]["src/lib.rs"]["behavior_checks"],
            serde_json::json!([1, 2, 3])
        );
        let rust = fs::read_to_string(output.join("generated-tests/src/lib.rs")).unwrap();
        assert!(rust.contains("crate::calendar::Month::length"));
        assert_eq!(rust.matches("unexpected u8 result").count(), 3);
        let replay = fs::read_to_string(output.join("verification.stdout")).unwrap();
        for id in 1..=3 {
            assert!(replay.contains(&format!("rusty_tests::case_{id} ... ok")));
        }
    }
    assert!(
        run("budget", checks, 2, Algorithm::RandomSearch)
            .unwrap_err()
            .contains("sample budget provides 2")
    );
    let unknown = serde_json::json!({name: [{"variant": "April", "argument": 2023, "expect": 30}]});
    assert!(
        run("unknown", unknown, 1, Algorithm::RandomSearch)
            .unwrap_err()
            .contains("unknown variant April")
    );
    let wrong =
        serde_json::json!({name: [{"variant": "February", "argument": 2023, "expect": 29}]});
    assert!(
        run("wrong", wrong, 1, Algorithm::RandomSearch)
            .unwrap_err()
            .contains("expected 29_u8")
    );
    assert!(fixture.0.join("wrong/evaluations.json").exists());
    assert!(!fixture.0.join("wrong/archive-import.json").exists());
    assert!(!fixture.0.join("wrong/summary.json").exists());
}

#[test]
fn distinct_enum_sampling_finishes_the_first_pass_before_repeating() {
    let fixture = Fixture::new(
        r#"
pub enum Digit { A, B, C, D, E, F, G, H, I }
impl Digit {
    pub fn read(self, _: i32) -> u8 {
        match self {
            Self::A => 0, Self::B => 1, Self::C => 2,
            Self::D => 3, Self::E => 4, Self::F => 5,
            Self::G => 6, Self::H => 7, Self::I => 8,
        }
    }
}
"#,
    );
    let corpus = fixture.0.join("digit.json");
    fs::write(
        &corpus,
        r#"{"Digit::read":[{"variant":"D","argument":2024,"expect":3}]}"#,
    )
    .unwrap();
    let run = |name, enum_sampling| {
        let mut config = fixture.config(name);
        config.samples = 12;
        rusty_unit_engine::search_with_options(
            config,
            rusty_unit_engine::Algorithm::DynaMosa,
            rusty_unit_engine::SearchOptions {
                enum_method_checks: Some(corpus.clone()),
                enum_sampling,
                ..Default::default()
            },
        )
        .unwrap()
    };
    use rusty_unit_engine::EnumSampling;
    let distinct = run("distinct", EnumSampling::Distinct);
    let repeat = run("repeat", EnumSampling::Distinct);
    let baseline = run("random", EnumSampling::Random);
    assert_eq!(distinct.candidates, repeat.candidates);
    assert_eq!(distinct.candidates[0], baseline.candidates[0]);
    assert_eq!(distinct.candidates[0].arguments, [3, 2024]);
    assert_eq!(distinct.candidates[0].expected_u8, Some(3));
    let first_pass = &distinct.candidates[..9];
    assert!(first_pass.iter().all(|case| case.parent_id.is_none()));
    assert_eq!(
        first_pass
            .iter()
            .map(|case| case.arguments[0])
            .collect::<std::collections::BTreeSet<_>>(),
        (0..9).collect()
    );
    assert_ne!(distinct.candidates, baseline.candidates);
    for (name, summary) in [("distinct", distinct), ("random", baseline)] {
        let report: serde_json::Value = serde_json::from_slice(
            &fs::read(fixture.0.join(name).join("coverage-by-function.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(report["schema_version"], 1);
        assert_eq!(report["enum_sampling"], name);
        assert_eq!(
            report["functions"],
            serde_json::json!({
                "Digit::read": { "covered_blocks": summary.covered_blocks, "total_blocks": summary.total_blocks }
            })
        );
        assert_eq!(summary.passed, 12);
    }
}

#[test]
fn enum_transitions_assert_variants_without_partial_eq() {
    let fixture = Fixture::new(
        r#"
mod calendar {
    pub enum Month { January, December }
    pub enum Other { January, December }
    impl Month {
        pub fn next(self) -> Self {
            match self { Self::January => Self::December, Self::December => Self::January }
        }
        pub fn previous(self) -> Self { self.next() }
        pub fn different(self) -> Other { Other::January }
    }
}
"#,
    );
    let corpus = fixture.0.join("transitions.json");
    let run = |name, checks: serde_json::Value| {
        fs::write(&corpus, serde_json::to_vec(&checks).unwrap()).unwrap();
        let mut config = fixture.config(name);
        config.samples = 8;
        rusty_unit_engine::search_with_options(
            config,
            rusty_unit_engine::Algorithm::DynaMosa,
            rusty_unit_engine::SearchOptions {
                enum_method_checks: Some(corpus.clone()),
                ..Default::default()
            },
        )
    };
    let next = "calendar::Month::next";
    let previous = "calendar::Month::previous";
    let checks = serde_json::json!({
        next: [{"variant": "December", "expect": "January"}],
        previous: [{"variant": "January", "expect": "December"}]
    });
    let summary = run("transitions", checks).unwrap();
    assert_eq!(summary.schema_version, 13);
    assert!(
        summary
            .candidates
            .iter()
            .all(|case| case.function == next || case.function == previous)
    );
    let checks: Vec<_> = summary
        .archive
        .iter()
        .filter_map(|case| {
            Some((
                case.id,
                case.function.as_str(),
                case.expected_variant.as_deref()?,
            ))
        })
        .collect();
    assert_eq!(checks, [(1, next, "January"), (2, previous, "December")]);
    let output = fixture.0.join("transitions");
    let replay = fs::read_to_string(output.join("verification.stdout")).unwrap();
    for (id, _, _) in checks {
        assert!(replay.contains(&format!("rusty_tests::case_{id} ... ok")));
    }
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(output.join("archive-import.json")).unwrap()).unwrap();
    assert_eq!(
        manifest["modules"]["src/lib.rs"]["behavior_checks"],
        serde_json::json!([1, 2])
    );
    let wrong = serde_json::json!({next: [{"variant": "December", "expect": "December"}]});
    assert!(
        run("wrong-transition", wrong)
            .unwrap_err()
            .contains("expected variant December")
    );
    assert!(
        !fixture
            .0
            .join("wrong-transition/archive-import.json")
            .exists()
    );
    let unknown = serde_json::json!({next: [{"variant": "December", "expect": "April"}]});
    assert!(
        run("unknown-transition", unknown)
            .unwrap_err()
            .contains("unknown expected variant April")
    );
    assert!(
        !fixture
            .0
            .join("unknown-transition/evaluations.json")
            .exists()
    );
}

#[test]
fn registry_dependency_and_default_features_replay_with_the_same_lockfile() {
    let source = r#"
#[cfg(not(feature = "enabled"))]
compile_error!("Cargo did not enable the default feature");

pub fn decode(input: i32) -> i32 {
    use serde::Deserialize;
    let value = serde::de::value::I32Deserializer::<serde::de::value::Error>::new(input);
    i32::deserialize(value).unwrap()
}
"#;
    let fixture = Fixture::new(source);
    let input = fixture.0.join("input");
    let manifest = input.join("Cargo.toml");
    let mut cargo_toml = fs::read_to_string(&manifest).unwrap();
    cargo_toml.push_str(
        "\n[dependencies]\nserde = \"1\"\n[features]\ndefault = [\"enabled\"]\nenabled = []\n",
    );
    fs::write(&manifest, cargo_toml).unwrap();
    let lockfile = std::process::Command::new("cargo")
        .args(["generate-lockfile", "--offline"])
        .current_dir(&input)
        .env("RUSTUP_TOOLCHAIN", rusty_unit_engine::toolchain())
        .output()
        .unwrap();
    assert!(
        lockfile.status.success(),
        "{}",
        String::from_utf8_lossy(&lockfile.stderr)
    );
    let lock_before = fs::read(input.join("Cargo.lock")).unwrap();

    let mut config = fixture.config("registry");
    config.samples = 4;
    let summary = search(config).unwrap();
    assert_eq!(summary.passed, 4);
    assert!(!summary.archive.is_empty());
    let root = fixture.0.join("registry");
    assert_eq!(fs::read(input.join("Cargo.lock")).unwrap(), lock_before);
    assert_eq!(
        fs::read(root.join("crate/Cargo.lock")).unwrap(),
        lock_before
    );
    assert_eq!(
        fs::read_to_string(input.join("src/lib.rs")).unwrap(),
        source
    );
    let mir: Analysis = serde_json::from_slice(&fs::read(root.join("mir.json")).unwrap()).unwrap();
    assert_eq!(mir.name, "engine_fixture");
    assert!(mir.functions.iter().any(|body| body.name == "decode"));
    let replay = fs::read_to_string(root.join("verification.stdout")).unwrap();
    for archived in summary.archive {
        assert!(replay.contains(&format!("rusty_tests::case_{} ... ok", archived.id)));
    }
}

#[test]
fn cli_uses_selected_features_during_analysis_execution_and_replay() {
    let fixture = Fixture::new(
        r#"
#[cfg(any(feature = "fallback", not(all(feature = "decode", feature = "extra"))))]
compile_error!("Cargo did not preserve the requested feature set");

#[cfg(feature = "decode")]
pub fn decode(input: i32) -> i32 { input }
"#,
    );
    let input = fixture.0.join("input");
    let manifest = input.join("Cargo.toml");
    let mut cargo_toml = fs::read_to_string(&manifest).unwrap();
    cargo_toml.push_str(
        "\n[features]\ndefault = [\"fallback\"]\nfallback = []\ndecode = []\nextra = []\n",
    );
    fs::write(manifest, cargo_toml).unwrap();
    let output = fixture.0.join("selected");
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_rusty-unit"))
        .args(["search", "--crate"])
        .arg(&input)
        .arg("--output")
        .arg(&output)
        .args([
            "--no-default-features",
            "--features",
            "decode,extra",
            "--samples",
            "1",
        ])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let metadata: serde_json::Value =
        serde_json::from_slice(&fs::read(output.join("dependencies.stdout")).unwrap()).unwrap();
    assert_eq!(
        metadata["resolve"]["nodes"][0]["features"],
        serde_json::json!(["decode", "extra"])
    );
    let replay = fs::read_to_string(output.join("verification.stdout")).unwrap();
    assert!(replay.contains("rusty_tests::case_1 ... ok"));
}

#[test]
fn method_search_runs_the_same_typed_sequence_with_and_without_instrumentation() {
    use rusty_unit_core::associated::MethodSignatures;
    use rusty_unit_core::test_case::{Signatures, Structs, TestCase};

    let source = include_str!("../examples/methods/src/lib.rs");
    let fixture = Fixture::new(source);
    let run = |name| {
        let mut config = fixture.config(name);
        config.samples = 8;
        search(config).unwrap()
    };
    let first = run("methods");
    let second = run("repeat");
    assert_eq!(first.schema_version, 3);
    assert_eq!(first.candidates, second.candidates);
    assert_eq!(first.archive, second.archive);
    assert_eq!(first.passed, first.candidates.len());
    assert_eq!(first.failed, 0);
    assert!(!first.archive.is_empty());

    let result = fixture.0.join("methods");
    let catalog: serde_json::Value =
        serde_json::from_slice(&fs::read(result.join("associated.json")).unwrap()).unwrap();
    assert_eq!(catalog["schema_version"], 1);
    let ir_bytes = fs::read(result.join("test-cases.json")).unwrap();
    assert_eq!(
        ir_bytes,
        fs::read(fixture.0.join("repeat/test-cases.json")).unwrap()
    );
    let ir: serde_json::Value = serde_json::from_slice(&ir_bytes).unwrap();
    assert_eq!(ir["schema_version"], 3);
    let methods: MethodSignatures = serde_json::from_value(ir["methods"].clone()).unwrap();
    let structs: Structs = serde_json::from_value(ir["structs"].clone()).unwrap();
    let signatures: Signatures = serde_json::from_value(ir["signatures"].clone()).unwrap();
    let analysis: Analysis =
        serde_json::from_slice(&fs::read(result.join("mir.json")).unwrap()).unwrap();
    let trace = fs::read_to_string(result.join("traces.txt")).unwrap();
    let entry_calls = observed_entries(&trace, &analysis);

    let archive_source = result.join("crate/src/lib.rs");
    let archived_rust = fs::read_to_string(&archive_source).unwrap();
    let standalone = result.join("generated-tests/src/lib.rs");
    let exported = fs::read_to_string(&standalone).unwrap();
    assert_eq!(archived_rust, format!("{source}\n{exported}"));
    assert!(exported.starts_with("#[cfg(test)]\nmod rusty_tests {\n    #[test]\n"));
    successful_format_check(&standalone);
    let expected = [
        "Point::new",
        "Point::read",
        "Point::update",
        "Point::read",
        "Point::finish",
    ];
    let mut first_rendered = String::new();
    let mut first_program = None;
    for (case, json) in first.candidates.iter().zip(ir["cases"].as_array().unwrap()) {
        assert_eq!(case.call_sequence, expected);
        assert_eq!(json["id"], case.id);
        assert_eq!(entry_calls[&case.id], expected);
        let program: TestCase = serde_json::from_value(json["program"].clone()).unwrap();
        assert_eq!(program.schema_version, 3);
        let rendered = program
            .render_with_methods(&signatures, &structs, &methods)
            .unwrap();
        if first.archive.contains(case) {
            assert_archived_program(&archived_rust, &rendered);
        }
        if first_program.is_none() {
            first_rendered = rendered;
            first_program = Some(program);
        }
    }
    assert!(!archived_rust.contains("rusty_monitor"));
    assert!(!result.join("crate/src/rusty_monitor.rs").exists());
    assert!(!result.join("crate/src/branch_distance.rs").exists());
    let verification = fs::read_to_string(result.join("verification.stdout")).unwrap();
    for case in &first.archive {
        assert!(verification.contains(&format!("rusty_tests::case_{} ... ok", case.id)));
    }
    assert_eq!(
        fs::read(fixture.0.join("input/src/lib.rs")).unwrap(),
        source.as_bytes()
    );
    assert!(!fixture.0.join("input/target").exists());

    // Both the IR and rustc reject a second owned call on the same receiver.
    let mut invalid = first_program.unwrap();
    invalid
        .statements
        .push(invalid.statements.last().unwrap().clone());
    let error = invalid
        .validate_with_methods(&signatures, &structs, &methods)
        .unwrap_err();
    assert!(error.contains("use after move"), "{error}");
    let finish = first_rendered.lines().last().unwrap();
    fs::write(
        &archive_source,
        format!("{source}\n#[test] fn duplicate_owned_receiver() {{\n{first_rendered}{finish}\n}}"),
    )
    .unwrap();
    let rejected = std::process::Command::new("cargo")
        .args(["check", "--offline", "--tests"])
        .current_dir(result.join("crate"))
        .env("RUSTUP_TOOLCHAIN", rusty_unit_engine::toolchain())
        .env("CARGO_TARGET_DIR", fixture.0.join("method-move-check"))
        .env("RUSTC_WRAPPER", "")
        .env("RUSTC_WORKSPACE_WRAPPER", "")
        .output()
        .unwrap();
    assert!(!rejected.status.success());
    let diagnostics = String::from_utf8_lossy(&rejected.stderr);
    assert!(diagnostics.contains("E0382"), "{diagnostics}");
}

fn successful_format_check(file: &std::path::Path) {
    let result = std::process::Command::new("rustfmt")
        .args(["--check", "--edition", "2024"])
        .arg(file)
        .env("RUSTUP_TOOLCHAIN", rusty_unit_engine::toolchain())
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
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
    let report = evaluation::read_report(&fixture.0.join("first"));
    let cases = report["cases"].as_array().unwrap();
    assert_eq!(
        cases
            .iter()
            .filter(|case| case["outcome"] == "failed")
            .count(),
        first.failed
    );
    for failed in cases.iter().filter(|case| case["outcome"] == "failed") {
        assert_eq!(failed["covered_blocks"], serde_json::json!([]));
        assert_eq!(failed["branch_fitness"], serde_json::json!([]));
    }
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
    let fixture = Fixture::new(
        "pub fn unsupported(x:&mut str)->bool { !x.is_empty() }
         pub struct Incomplete { pub value: i32 }
         impl Incomplete { pub fn read(&self) -> i32 { self.value } }",
    );
    let error = search(fixture.config("unsupported")).err().unwrap();
    assert!(error.contains("no supported"), "{error}");
    assert!(error.contains("unsupported parameter types"), "{error}");
    let output = fixture.0.join("unsupported");
    let report: rusty_unit_core::report::SkipReport =
        serde_json::from_slice(&fs::read(output.join("skipped.json")).unwrap()).unwrap();
    assert!(report.driver_report_available);
    assert_eq!(report.name, "engine_fixture");
    assert!(report.items.iter().any(|item| {
        item.path == "unsupported" && item.reason == "unsupported parameter types"
    }));
    assert!(report.items.iter().any(|item| {
        item.path == "Incomplete"
            && item.scope == rusty_unit_core::report::SkipScope::MethodSequence
    }));
    assert!(!output.join("execution.stdout").exists());
    assert!(!output.join("summary.json").exists());
}

#[cfg(unix)]
#[test]
fn search_can_report_exclusions_without_a_driver_skip_export() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let fixture = Fixture::new("pub fn unsupported(x:&mut str)->bool { !x.is_empty() }");
    let mut config = fixture.config("older-driver");
    symlink(&config.driver, fixture.0.join("driver")).unwrap();
    config.driver = fixture.0.join("without-skip-export");
    fs::write(
        &config.driver,
        "#!/bin/sh\nunset RU_SKIPPED_OUTPUT\nexec \"$(dirname \"$0\")/driver\" \"$@\"\n",
    )
    .unwrap();
    fs::set_permissions(&config.driver, fs::Permissions::from_mode(0o755)).unwrap();
    let output = config.output.clone();
    let error = search(config).unwrap_err();
    assert!(
        error.contains("driver did not provide skip diagnostics"),
        "{error}"
    );
    let report: rusty_unit_core::report::SkipReport =
        serde_json::from_slice(&fs::read(output.join("skipped.json")).unwrap()).unwrap();
    assert!(!report.driver_report_available);
    assert_eq!(report.items.len(), 1);
    assert_eq!(report.items[0].reason, "unsupported parameter types");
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
    let result = fixture.0.join("slow");
    let report = evaluation::read_report(&result);
    assert_eq!(report["status"], "timed_out");
    let log = fs::read_to_string(result.join("execution.stdout")).unwrap();
    let case_started = log.lines().any(|line| {
        serde_json::from_str::<serde_json::Value>(line)
            .is_ok_and(|event| event["type"] == "test" && event["event"] == "started")
    });
    assert_eq!(
        report["cases"][0]["outcome"],
        if case_started { "timed_out" } else { "unknown" }
    );
    assert_eq!(report["cases"][0]["branch_fitness"], serde_json::json!([]));
    assert!(!result.join("summary.json").exists());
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

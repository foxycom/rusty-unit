use std::path::{Path, PathBuf};
use std::process::ExitCode;

use rusty_unit_engine::{
    Algorithm, Config, SearchOptions, preview_archive_import, preview_archive_patch,
    search_with_options,
};

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.is_empty() || args == ["--help"] {
        println!(
            "rusty-unit search --crate PATH --output NEW_DIRECTORY [--package NAME] [--driver PATH] [--seed N] [--samples N] [--timeout-seconds N] [--features LIST] [--no-default-features] [--parser-corpus PATH] [--enum-method-checks PATH] [--enum-sampling distinct|random] [--algorithm random-search|constant-seeding|callable-seeding|crossover|fixed-target-selection|dynamosa|scalar-mutation|structural-mutation]\nrusty-unit import-preview --archive RUN_DIRECTORY --crate PATH\n\nDefault algorithm: random-search. The default enum policy tries each variant before repeating.\nScope: select one library from a standalone package or workspace root. Supports cached registry dependencies and local paths inside that root.\nSources are copied, never modified in place. Generated tests have no inferred assertions."
        );
        println!(
            "rusty-unit import-patch --archive RUN_DIRECTORY --crate PATH\nUse --repeated-move-checks PATH for explicit checks or --board-sequences PATH for bounded stateful generation."
        );
        return ExitCode::SUCCESS;
    }
    let result = (|| {
        if matches!(args[0].as_str(), "import-preview" | "import-patch") {
            return import_preview(&args[0], &args[1..]);
        }
        if args[0] != "search" {
            return Err("invalid arguments; use --help".into());
        }
        let mut input = None;
        let mut output = None;
        let mut driver = std::env::current_exe()
            .map_err(|e| e.to_string())?
            .with_file_name("rusty-unit-driver");
        let mut seed = 1;
        let mut samples = 64;
        let mut timeout_seconds = 120;
        let mut algorithm = Algorithm::default();
        let mut search_options = SearchOptions::default();
        let mut seen = std::collections::BTreeSet::new();
        let mut options = args[1..].iter();
        while let Some(option) = options.next() {
            if !seen.insert(option) {
                return Err(format!("duplicate option {option}"));
            }
            if option == "--no-default-features" {
                search_options.cargo_features.no_default_features = true;
                continue;
            }
            let value = options
                .next()
                .filter(|value| !value.starts_with("--"))
                .ok_or_else(|| format!("{option} requires a value"))?;
            match option.as_str() {
                "--crate" => input = Some(PathBuf::from(value)),
                "--output" => output = Some(PathBuf::from(value)),
                "--driver" => driver = PathBuf::from(value),
                "--seed" => seed = value.parse().map_err(|_| "invalid seed")?,
                "--samples" => samples = value.parse().map_err(|_| "invalid sample count")?,
                "--algorithm" => algorithm = value.parse()?,
                "--features" => search_options.cargo_features.features = Some(value.clone()),
                "--parser-corpus" => search_options.parser_corpus = Some(PathBuf::from(value)),
                "--enum-method-checks" => {
                    search_options.enum_method_checks = Some(PathBuf::from(value))
                }
                "--enum-sampling" => search_options.enum_sampling = value.parse()?,
                "--repeated-move-checks" => {
                    search_options.repeated_move_checks = Some(PathBuf::from(value))
                }
                "--board-sequences" => search_options.board_sequences = Some(PathBuf::from(value)),
                "--package" => search_options.package = Some(value.clone()),
                "--timeout-seconds" => {
                    timeout_seconds = value.parse().map_err(|_| "invalid timeout")?
                }
                option => return Err(format!("unknown option {option}")),
            }
        }
        let summary = search_with_options(
            Config {
                input: input.ok_or("--crate is required")?,
                output: output.ok_or("--output is required")?,
                driver,
                seed,
                samples,
                timeout_seconds,
            },
            algorithm,
            search_options,
        )?;
        println!(
            "{} candidates; {} passed, {} panicked; {} archived; {}/{} normal-flow blocks covered",
            summary.candidates.len(),
            summary.passed,
            summary.failed,
            summary.archive.len(),
            summary.covered_blocks,
            summary.total_blocks
        );
        Ok::<(), String>(())
    })();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("rusty-unit: {error}");
            ExitCode::FAILURE
        }
    }
}

fn import_preview(command: &str, args: &[String]) -> Result<(), String> {
    let usage = format!("expected {command} --archive RUN_DIRECTORY --crate PATH");
    let [first, first_value, second, second_value] = args else {
        return Err(usage);
    };
    let (archive, workspace) = match (first.as_str(), second.as_str()) {
        ("--archive", "--crate") => (first_value, second_value),
        ("--crate", "--archive") => (second_value, first_value),
        _ => return Err(usage),
    };
    if command == "import-patch" {
        print!(
            "{}",
            preview_archive_patch(Path::new(archive), Path::new(workspace))?
        );
        return Ok(());
    }
    let preview = preview_archive_import(Path::new(archive), Path::new(workspace))?;
    println!(
        "{}",
        serde_json::to_string_pretty(&preview).map_err(|error| error.to_string())?
    );
    Ok(())
}

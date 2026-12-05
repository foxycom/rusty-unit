use std::path::PathBuf;
use std::process::ExitCode;

use rusty_unit_engine::{Algorithm, CargoFeatures, Config, search_with_cargo_features};

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.is_empty() || args == ["--help"] {
        println!(
            "rusty-unit search --crate PATH --output NEW_DIRECTORY [--driver PATH] [--seed N] [--samples N] [--timeout-seconds N] [--features LIST] [--no-default-features] [--algorithm random-search|constant-seeding|callable-seeding|crossover|fixed-target-selection|dynamosa|scalar-mutation|structural-mutation]\n\nDefault algorithm: random-search.\nScope: standalone libraries with cached registry dependencies; root functions, public functions taking one &str, simple generic calls and struct arguments, and bounded inherent method sequences with scoped borrows. Struct fields: i32/bool.\nSources are copied, never modified in place. Generated tests have no inferred assertions."
        );
        return ExitCode::SUCCESS;
    }
    let result = (|| {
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
        let mut cargo_features = CargoFeatures::default();
        let mut seen = std::collections::BTreeSet::new();
        let mut options = args[1..].iter();
        while let Some(option) = options.next() {
            if !seen.insert(option) {
                return Err(format!("duplicate option {option}"));
            }
            if option == "--no-default-features" {
                cargo_features.no_default_features = true;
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
                "--features" => cargo_features.features = Some(value.clone()),
                "--timeout-seconds" => {
                    timeout_seconds = value.parse().map_err(|_| "invalid timeout")?
                }
                option => return Err(format!("unknown option {option}")),
            }
        }
        let summary = search_with_cargo_features(
            Config {
                input: input.ok_or("--crate is required")?,
                output: output.ok_or("--output is required")?,
                driver,
                seed,
                samples,
                timeout_seconds,
            },
            algorithm,
            cargo_features,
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

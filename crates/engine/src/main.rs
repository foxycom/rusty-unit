use std::path::PathBuf;
use std::process::ExitCode;

use rusty_unit_engine::{Algorithm, Config, search_with_algorithm};

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.is_empty() || args == ["--help"] {
        println!(
            "rusty-unit search --crate PATH --output NEW_DIRECTORY [--driver PATH] [--seed N] [--samples N] [--timeout-seconds N] [--algorithm random-search|constant-seeding|callable-seeding|crossover|fixed-target-selection|dynamosa|scalar-mutation|structural-mutation]\n\nDefault algorithm: random-search.\nScope: standalone libraries using default features and cached registry dependencies; root functions, simple generic calls and struct arguments, and bounded inherent method sequences with scoped borrows. Struct fields: i32/bool.\nSources are copied, never modified in place. Generated tests have no inferred assertions."
        );
        return ExitCode::SUCCESS;
    }
    let result = (|| {
        if args[0] != "search" || (args.len() - 1) % 2 != 0 {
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
        let mut seen = std::collections::BTreeSet::new();
        for pair in args[1..].chunks_exact(2) {
            if !seen.insert(&pair[0]) {
                return Err(format!("duplicate option {}", pair[0]));
            }
            match pair[0].as_str() {
                "--crate" => input = Some(PathBuf::from(&pair[1])),
                "--output" => output = Some(PathBuf::from(&pair[1])),
                "--driver" => driver = PathBuf::from(&pair[1]),
                "--seed" => seed = pair[1].parse().map_err(|_| "invalid seed")?,
                "--samples" => samples = pair[1].parse().map_err(|_| "invalid sample count")?,
                "--algorithm" => algorithm = pair[1].parse()?,
                "--timeout-seconds" => {
                    timeout_seconds = pair[1].parse().map_err(|_| "invalid timeout")?
                }
                option => return Err(format!("unknown option {option}")),
            }
        }
        let summary = search_with_algorithm(
            Config {
                input: input.ok_or("--crate is required")?,
                output: output.ok_or("--output is required")?,
                driver,
                seed,
                samples,
                timeout_seconds,
            },
            algorithm,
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

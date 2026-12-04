#![feature(rustc_private)]

extern crate rustc_driver;
extern crate rustc_interface;

use std::path::Path;
use std::process::{Command, ExitCode};

struct CompilerCallbacks;

impl rustc_driver::Callbacks for CompilerCallbacks {
    fn config(&mut self, config: &mut rustc_interface::interface::Config) {
        // Change only the fallback. rustc still parses explicit --sysroot options,
        // including options in response files, and handles all other flags itself.
        config.opts.sysroot.default = env!("RUSTY_UNIT_SYSROOT").into();
    }
}

fn compiler_args() -> Result<Vec<String>, String> {
    let mut args: Vec<String> = std::env::args().collect();

    // Cargo invokes RUSTC_WRAPPER as `wrapper /path/to/rustc <rustc arguments>`.
    // Direct invocations keep our executable name as rustc's argv[0].
    if args.get(1).is_some_and(|arg| {
        Path::new(arg)
            .file_stem()
            .is_some_and(|name| name == "rustc")
    }) {
        args.remove(0);
        let output = Command::new(&args[0])
            .arg("--print=sysroot")
            .output()
            .map_err(|error| format!("could not query Cargo's compiler: {error}"))?;
        if !output.status.success() {
            return Err("could not query Cargo's compiler sysroot".into());
        }
        let sysroot = String::from_utf8(output.stdout)
            .map_err(|error| format!("compiler sysroot is not UTF-8: {error}"))?;
        if Path::new(sysroot.trim()) != Path::new(env!("RUSTY_UNIT_SYSROOT")) {
            return Err(format!(
                "compiler toolchain mismatch: this driver requires the toolchain at {}. \
                 Run Cargo with the nightly pinned in compiler/driver/rust-toolchain.toml",
                env!("RUSTY_UNIT_SYSROOT")
            ));
        }
    }

    Ok(args)
}

fn main() -> ExitCode {
    let args = match compiler_args() {
        Ok(args) => args,
        Err(error) => {
            eprintln!("rusty-unit-driver: {error}");
            return ExitCode::FAILURE;
        }
    };

    rustc_driver::catch_with_exit_code(|| {
        rustc_driver::compiler_entrypoint(&args, &mut CompilerCallbacks);
    })
}

#![feature(rustc_private)]

extern crate rustc_abi;
extern crate rustc_driver;
extern crate rustc_hir;
extern crate rustc_infer;
extern crate rustc_interface;
extern crate rustc_middle;
extern crate rustc_span;
extern crate rustc_trait_selection;

mod associated;
mod branch;
mod generic;
mod generic_struct;
mod hir;
mod instrument;
mod mir;
mod output;

use rusty_unit_core::{model, report};

use std::path::Path;
use std::process::{Command, ExitCode};

struct CompilerCallbacks {
    selected_package: bool,
    hir: Option<hir::Options>,
    mir: Option<mir::Options>,
    instrument: Option<String>,
    error: Option<String>,
}

impl rustc_driver::Callbacks for CompilerCallbacks {
    fn config(&mut self, config: &mut rustc_interface::interface::Config) {
        // Change only the fallback. rustc still parses explicit --sysroot options,
        // including options in response files, and handles all other flags itself.
        config.opts.sysroot.default = env!("RUSTY_UNIT_SYSROOT").into();
        if self.selected_package
            && let Some(target) = &self.instrument
        {
            instrument::configure(config, target);
        }
    }

    fn after_analysis<'tcx>(
        &mut self,
        _compiler: &rustc_interface::interface::Compiler,
        tcx: rustc_middle::ty::TyCtxt<'tcx>,
    ) -> rustc_driver::Compilation {
        if !self.selected_package {
            return rustc_driver::Compilation::Continue;
        }
        if let Some(options) = &self.hir {
            if !tcx.sess.opts.test
                && tcx.crate_name(rustc_span::def_id::LOCAL_CRATE).as_str() == options.crate_name
            {
                if let Err(error) = options.write(tcx) {
                    self.error = Some(error);
                    return rustc_driver::Compilation::Stop;
                }
            }
        }
        if let Some(options) = &self.mir {
            if !tcx.sess.opts.test
                && tcx.crate_name(rustc_span::def_id::LOCAL_CRATE).as_str() == options.crate_name
            {
                if let Err(error) = options.write(tcx) {
                    self.error = Some(error);
                    return rustc_driver::Compilation::Stop;
                }
            }
        }
        rustc_driver::Compilation::Continue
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
                 Run Cargo with the nightly pinned in the root rust-toolchain.toml",
                env!("RUSTY_UNIT_SYSROOT")
            ));
        }
    }

    Ok(args)
}

fn main() -> ExitCode {
    let instrument = match instrument::from_env() {
        Ok(options) => options,
        Err(error) => {
            eprintln!("rusty-unit-driver: {error}");
            return ExitCode::FAILURE;
        }
    };
    let mir = match mir::Options::from_env() {
        Ok(options) => options,
        Err(error) => {
            eprintln!("rusty-unit-driver: {error}");
            return ExitCode::FAILURE;
        }
    };
    let hir = match hir::Options::from_env() {
        Ok(options) => options,
        Err(error) => {
            eprintln!("rusty-unit-driver: {error}");
            return ExitCode::FAILURE;
        }
    };
    let args = match compiler_args() {
        Ok(args) => args,
        Err(error) => {
            eprintln!("rusty-unit-driver: {error}");
            return ExitCode::FAILURE;
        }
    };

    rustc_driver::catch_with_exit_code(|| {
        let mut callbacks = CompilerCallbacks {
            selected_package: std::env::var_os("RU_PACKAGE_DIR").is_none_or(|directory| {
                std::env::var_os("CARGO_MANIFEST_DIR").as_ref() == Some(&directory)
            }),
            instrument,
            hir,
            mir,
            error: None,
        };
        rustc_driver::compiler_entrypoint(&args, &mut callbacks);
        if let Some(error) = callbacks.error {
            eprintln!("rusty-unit-driver: analysis: {error}");
            ExitCode::FAILURE
        } else {
            ExitCode::SUCCESS
        }
    })
}

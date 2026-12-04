# Modern RustyUnit compiler driver

This is the first incremental migration step. It embeds `rustc_driver` from
`nightly-2026-12-04` and passes compilation through unchanged. It does **not** yet
extract HIR/MIR, instrument code, generate tests, or replace the legacy binaries.
The original compiler implementation and its 2022 toolchain remain in the parent
directory as a reference.

## Build and verify

With rustup and a native linker installed, run from the repository root:

```sh
make driver
make test-driver
```

Alternatively, run inside this directory:

```sh
cargo build --locked
cargo test --locked
cargo fmt --check
```

The local toolchain file selects the dated nightly and requests `rustc-dev`,
`llvm-tools`, and `rustfmt`. There are no crates.io dependencies, and no Rust
source checkout, Java runtime, or database is needed. The smoke tests compile a
dependency-free fixture in temporary working copies, including paths with spaces.

## Use as a Cargo wrapper

After building, invoke Cargo from the **target crate's** directory, using the same
toolchain as the driver. Replace the example wrapper path with an absolute path:

```sh
RUSTC_WRAPPER=/absolute/path/to/rusty-unit/compiler/driver/target/debug/rusty-unit-driver \
  cargo +nightly-2026-12-04 test
```

`RUSTC_WORKSPACE_WRAPPER` is supported too. Do not combine this driver with another
wrapper yet. Direct rustc-style invocation is also supported:

```sh
./target/debug/rusty-unit-driver --version --verbose
./target/debug/rusty-unit-driver --crate-type=lib /absolute/path/to/lib.rs
```

The default sysroot is captured from the compiler used to build the driver, not
looked up using the current directory or the default toolchain. An explicit
`--sysroot PATH` or `--sysroot=PATH` is preserved. In Cargo-wrapper mode, a compiler
from another toolchain is rejected rather than mixing incompatible internals and
standard libraries. Compiler diagnostics and compilation failure exit codes are
preserved; no emit flags, warning overrides, or RustyUnit environment variables
are added.

On macOS and Linux, the build embeds a runtime library search path so the binary
can locate `librustc_driver` outside `cargo run`. Keep the build toolchain installed
at its original location. The binary is not a self-contained Rust distribution;
Windows support has not been verified.

## Next milestone

Add read-only HIR extraction for a minimal set of functions and structs, retaining
the existing JSON contract with the Java generator. MIR instrumentation and the
search algorithms are deliberately outside this milestone.

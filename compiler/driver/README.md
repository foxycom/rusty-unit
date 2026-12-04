# Modern RustyUnit compiler driver

This embeds `rustc_driver` from `nightly-2026-12-04`. By default it passes compilation
through unchanged. The second migration milestone adds opt-in, read-only HIR
extraction for a small subset of Rust. It does **not** yet analyze MIR, instrument
code, generate tests, or replace the legacy binaries.
The original compiler implementation and its 2022 toolchain remain in the parent
directory as a reference.

## Build and verify

With rustup and a native linker installed, run from the repository root:

```sh
make driver
make test-driver
make analyze-example
```

Alternatively, run inside this directory:

```sh
cargo build --locked
cargo test --locked
cargo fmt --check
```

The local toolchain file selects the dated nightly and requests `rustc-dev`,
`llvm-tools`, and `rustfmt`. Cargo downloads Serde and serde_json on first build;
their resolved versions are recorded in the lockfile. No Rust source checkout,
Java runtime, or database is needed. Tests compile small fixtures in temporary
working copies, including paths with spaces and a local dependency crate.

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

## Read-only HIR analysis

From the repository root, `make analyze-example` exports a small fixture to
`compiler/driver/target/hir-example.json`. The fixture's source is not modified.

To analyze a library through Cargo, use the same toolchain and set both options:

```sh
RU_CRATE_NAME=my_crate \
RU_HIR_OUTPUT=/absolute/path/to/analysis/hir.json \
RUSTC_WRAPPER=/absolute/path/to/rusty-unit/compiler/driver/target/debug/rusty-unit-driver \
  cargo +nightly-2026-12-04 check --lib
```

- `RU_HIR_OUTPUT` enables analysis and must be an absolute file path. Its parent
  directories are created, and an existing output file is replaced, not appended.
- `RU_CRATE_NAME` is the rustc crate identifier (usually the Cargo package name
  with hyphens replaced by underscores). Only this crate is exported; dependencies
  and test-harness builds are excluded.
- Without `RU_HIR_OUTPUT`, the driver remains a pass-through wrapper.
- Cargo must actually invoke rustc for the export to run. When its build is cached,
  use `cargo +nightly-2026-12-04 clean -p my-crate` before requesting a fresh export.

The supported subset is deliberately small:

- Safe, synchronous, non-generic free functions with Rust ABI, including functions
  in nested modules. Functions defined inside other functions are excluded.
- Named, non-generic structs and their named fields. A constructor is marked
  non-public if the struct or any of its fields is non-public.
- Integer types, `f32`, `f64`, `bool`, `char`, `str`, shared/mutable references, and
  non-generic local struct types. A unit return becomes `null`. Type aliases are
  resolved through rustc's type queries and normalization.

Unsupported function signatures and struct declarations are reported on stderr
and skipped. Associated items, enums, traits, generics, tuple/unit struct
constructors, raw pointers, arrays, slices, external structs, and async/unsafe
functions are not exported in this milestone. This is not yet a full replacement
for the legacy analyzer.

The top-level JSON keys remain `name`, `callables`, and `impls`. The latter is
currently empty. The `Function`, `StructInit`, `Prim`, `Ref`, and `Struct` tags and
primitive wire names match the original Java deserializers. Local item paths are
crate-relative (e.g. `nested::echo`), and source paths are absolute. Golden-file
tests check this contract; the Java runtime integration has not yet been rerun.

## Next milestone

Add read-only MIR extraction for the same small fixtures and verify their control
flow before porting instrumentation. Keep extending the HIR subset separately;
the Java search algorithms remain unchanged until the compiler-side data is ready.

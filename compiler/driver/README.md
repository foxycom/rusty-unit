# Modern RustyUnit compiler driver

This embeds `rustc_driver` from `nightly-2026-12-04`. By default it passes compilation
through unchanged. It has opt-in HIR and MIR analysis, a readable HIR report, and
experimental normal-flow block instrumentation for a small subset of Rust.
The execution-feedback smoke test uses a tiny test-only generator. Initial integer
comparison distances and branch-goal fitness are available, and the native Rust
engine implements the supported search modes including bounded DynaMOSA. Both
the 2022 compiler reference and the original Java reference tree have been
retired from `legacy/` and remain recoverable from Git history.

## Build and verify

With rustup and a native linker installed, run from the repository root:

```sh
make driver
make test-core
make test-driver
make analyze-example
make feedback-example
make distance-example
```

Alternatively, run inside this directory:

```sh
cargo build --locked -p rusty-unit-driver
cargo test --locked --workspace
cargo fmt --all --check
```

The root toolchain file selects the dated nightly and requests `rustc-dev`,
`llvm-tools`, and `rustfmt`. Cargo downloads Serde and serde_json on first build;
their resolved versions are recorded in the root workspace lockfile. Shared
models, reports, graph algorithms, distances and fitness live in `../../crates/core`
without compiler dependencies. The workspace preserves `compiler/driver/target`
as its shared build-output directory. The root toolchain selector is the only
selector for active code; historical selectors stay in excluded reference folders.
No Rust source checkout,
Java runtime, or database is needed. Tests compile small fixtures in temporary
working copies, including paths with spaces and a local dependency crate.

## VS Code and rust-analyzer

Open the repository root in VS Code. Its `.vscode/settings.json` explicitly links
the root `Cargo.toml` workspace and uses its pinned toolchain for analyzer
Cargo/rustc queries. `rust-analyzer.rustc.source = "discover"` enables discovery
of compiler sources installed with `rustc-dev`; `rust-src` supplies the standard
library sources and is included in our toolchain file.

The old parent manifest and its 2022 selector were retired with `legacy/compiler`.
They no longer shadow active code or trigger old-toolchain discovery here.
The active workspace is rooted at `Cargo.toml`.
After changing settings, run **rust-analyzer: Restart server** if needed.

See the official [linked-projects configuration](https://rust-analyzer.github.io/book/configuration.html#rust-analyzerlinkedprojects)
and [compiler-source configuration](https://rust-analyzer.github.io/book/configuration.html#rust-analyzerrustcsource).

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
`compiler/driver/target/hir-example.json`, `hir-example.txt`, and `mir-example.json`.
The fixture's source is not modified.

To analyze a library through Cargo, use the same toolchain and set both options:

```sh
RU_CRATE_NAME=my_crate \
RU_HIR_OUTPUT=/absolute/path/to/analysis/hir.json \
RUSTC_WRAPPER=/absolute/path/to/rusty-unit/compiler/driver/target/debug/rusty-unit-driver \
  cargo +nightly-2026-12-04 check --lib
```

- `RU_HIR_OUTPUT` enables analysis and must be an absolute file path. Its parent
  directories are created, and an existing output file is replaced, not appended.
- `RU_HIR_REPORT` optionally writes a Rust-like text summary from the same internal
  model. It can be used without `RU_HIR_OUTPUT`; the legacy JSON format is unchanged.
- `RU_CRATE_NAME` is the rustc crate identifier (usually the Cargo package name
  with hyphens replaced by underscores). Only this crate is exported; dependencies
  and test-harness builds are excluded.
- The engine also sets `RU_PACKAGE_DIR` to the selected copied package directory
  so that even a workspace dependency with the same rustc crate name is not
  analyzed or instrumented.
- Without any analysis/instrumentation options, the driver is a pass-through wrapper.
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
and skipped. The legacy HIR output excludes associated items, enums, traits,
generics, tuple/unit struct constructors, raw pointers, arrays, slices, external structs, and async/unsafe
functions are not exported in this milestone. This is not yet a full replacement
for the legacy analyzer.

The top-level JSON keys remain `name`, `callables`, and `impls`. The latter is
currently empty. The `Function`, `StructInit`, `Prim`, `Ref`, and `Struct` tags and
primitive wire names match the original Java deserializers. Local item paths are
crate-relative (e.g. `nested::echo`), and source paths are absolute. Golden-file
tests check this contract; the Java runtime integration has not yet been rerun.

### Skip diagnostics

Set `RU_SKIPPED_OUTPUT` to an absolute file path and `RU_CRATE_NAME` to the
selected crate name. This opt-in, schema-1 JSON report can be written on its own
or alongside the HIR, associated, and generic catalogs. It records compiler
discovery exclusions and rejected generic instantiations; it does not change
the other catalogs. A compiler-stage exclusion may still be accepted by another
discovery route, for example when the engine can discard an opaque parser
result. The engine reconciles those routes and adds its own filtering decisions
to the final report.

### Inherent-call catalog

Set `RU_ASSOCIATED_OUTPUT` to an absolute JSON path and `RU_CRATE_NAME` to the
target crate. The catalog can be generated with or without the legacy HIR
outputs; their formats do not change. As with those outputs, dependencies and
test harnesses are not exported.

The separate catalog records the crate name and methods sorted by
crate-relative path (e.g. `Point::update`). Each entry
includes the owner, source file, visibility, receiver mode (`static`, `owned`,
`shared`, or `mutable`), and typed signature excluding the receiver.
Public, non-generic crate-root named structs with public i32/bool fields and
their inherent impls in the same file are supported. Calls must be public, safe
and synchronous. Arguments may be i32/bool or call-bounded references
(`&Self`, `&mut Self`) to the same struct. Returns may be unit, scalar, or
owned `Self`. Reference-bearing catalogs use schema 2 and encode these
parameters as `{"reference":{"owner":"Point","mutable":false}}`. Catalogs
without reference parameters retain schema 1. Unsupported methods, including
trait impls, other receiver types, static lifetimes and reference returns, are
skipped with a diagnostic. The driver checks lifetimes before erasing regions.

### Concrete generic calls

Set `RU_GENERIC_OUTPUT` to an absolute JSON path and `RU_CRATE_NAME` to the
target crate. The catalog is separate from the unchanged legacy HIR outputs.
Schema 1 lists targets by crate-root path with source file, concrete type
argument, and instantiated signature.

The driver considers public, safe, synchronous Rust-ABI free functions with
one explicit type parameter and simple trait bounds on that parameter.
Inputs and outputs use scalars or the type parameter, with unit also allowed
as output. It tests `i32` then `bool` against rustc's trait solver, without
assuming the function's generic bounds are already true. Unproven candidates
are reported and not exported. The driver selects at most one type per body.
Lifetime or const parameters and projections in generic free-function
signatures are outside this subset.

The MIR export and runtime instrumentation identify the generic **definition**,
not independent monomorphizations. The catalog records the selected type
separately so the engine can emit an explicitly instantiated call.

### Concrete generic structs

The same export uses schema 2 when it includes concrete struct definitions or
consumers. For public, named crate-root structs with one type parameter, the
driver checks `i32` and `bool` against rustc's trait solver and substitutes the
valid arguments into each public field using compiler type queries. Field
declarations must be scalar or be the type parameter itself. Nested generic
fields, associated types, private fields, and other concrete arguments are
skipped with a diagnostic.

The catalog also lists supported public, monomorphic, crate-root free functions
taking these structs by value, with optional scalar arguments and scalar or
unit output. MIR and instrumentation identify each consumer by its own name,
not by the struct's name. These definitions and consumers do not change the
legacy HIR payload. Catalogs with only generic free-function targets keep
schema 1.

### Methods on a concrete generic owner

`RU_ASSOCIATED_OUTPUT` uses schema 3 when it includes methods from a generic
inherent impl. The supported owner shape is `impl<T> Packet<T>`, optionally
with simple trait bounds on `T`. The driver tries `i32` then `bool` against
both the impl and any method-local trait bounds. It selects at most one
instantiation per MIR body and records its typed owner plus the instantiated
signature. For example, `Packet::<i32>::read` may have the concrete return
type `i32` after rustc resolves `<T as Measure>::Reading`. Unproven bounds,
failed normalization and unsupported resolved signature types are skipped
with a diagnostic.

Public, safe, synchronous methods may use scalar arguments, and the same
receiver modes as ordinary inherent methods. Extra reference parameters,
method-level generics, and trait impls as direct targets remain unsupported.
MIR and the runtime trace use the selected path as the label for the shared
definition, not as evidence of which monomorphization entered it. Older
associated catalogs retain schema 1 or 2 when no generic owner is exported.

## Read-only MIR and control dependence

Set `RU_MIR_OUTPUT` to an absolute JSON path and `RU_CRATE_NAME` to the target crate.
It can be combined with the HIR outputs and the callable catalogs. The exporter
reads `optimized_mir` for supported free functions and inherent methods,
including the definition of an eligible generic free function,
without overriding any compiler query. Methods add function entries to the
existing MIR schema; they use the same crate-relative paths as the catalog.

The versioned MIR format records the compiler version, functions and trace IDs,
entry blocks, basic-block statements, terminator kinds/debug text, source locations,
and CFG edges labeled as `normal`, `unwind`, or `imaginary`. Statements and raw
terminator text are diagnostic compiler output, not a stable parsing interface.
This new MIR schema is not yet the legacy Java CDG serialization format.

With `RU_MIR_COMPARISON_CONSTANTS=1`, MIR schema 2 adds an optional
`comparison_constants` map from callable paths to sorted, unique `i32` values.
Values come from already resolved constant operands of recognized comparisons
feeding boolean switches; unresolved constants, other integer types, and integer
`match` arms are not exported. A function without matching operands has no entry.
Without that flag the driver still writes schema 1.

The additive `string_targets` list names public free functions with exactly
one shared `&str` argument whose definition path is accessible from the crate
root. These functions have ordinary MIR entries and instrumentation even
when their discarded return type cannot be represented in the legacy HIR
schema. The additive `result_string_targets` and
`duration_result_string_targets` subsets identify standard Rust `Result`
and `Result<Duration, _>` respectively, using compiler type identity. The HIR
wire format is unchanged.

Control dependence is computed separately over entry-reachable **normal** edges,
excluding cleanup and imaginary flow. Multiple terminal blocks share a virtual
exit. Post-dominance is termination-insensitive (finite paths to that exit), and
loop self-dependencies are retained. If any reachable region has no path to a
terminal, its function is marked `unavailable_nonterminating_region` and its CDG
edges are left empty. Unwind edges remain visible in the CFG export but are not
coverage objectives in this milestone. No fictitious exit is added to an infinite
loop. Graph tests cover diamonds, joins, nested branches, loops, multiple returns,
unreachable blocks, and functions with nonterminating regions.

Basic-block identities depend on the exact compiler, source, cfgs, and optimization
settings. Use matching build settings for analysis and instrumented execution;
block numbers are not a cross-version persistence format.

## Experimental instrumentation and feedback

`make feedback-example` runs a self-contained smoke test:

1. Analyze the fixture's callable signature and unmodified optimized MIR.
2. Generate three test cases from a fixed `i32` boundary pool in a temporary copy.
3. Compile that copy with opt-in MIR instrumentation and the small supplied monitor.
4. Execute the tests and verify their real block traces against the analyzed CFG.

The fixture's original assertion-based tests are executed too. The generated
boundary tests cover all normal-flow blocks of its classification function.
This validates a limited analysis/generation/execution/feedback loop, **not**
DynaMOSA, general-purpose test generation, generated oracles, or branch distances.

Instrumentation is off by default. To try it on an appropriate scratch crate:

- Copy `runtime/monitor.rs` into its source as `rusty_monitor.rs`, copy
  `../../crates/core/src/distance.rs` beside it as `branch_distance.rs`, and declare
  `pub mod rusty_monitor;`. Generated tests should call `set_test_id` before SUT calls.
- Set `RU_INSTRUMENT=1`, `RU_CRATE_NAME`, `RU_TRACE_FILE`, and the wrapper path when
  running `cargo +nightly-2026-12-04 test`. Use a separate `CARGO_TARGET_DIR` from
  the analysis build so Cargo cannot reuse a non-instrumented artifact.
- Analyze and instrument in **separate builds**. Combining `RU_MIR_OUTPUT` with
  instrumentation is rejected to avoid labeling modified MIR as the original.

The provider wraps the compiler's original optimized-MIR provider and inserts a
monitor call before each normal basic block of supported free functions and
inherent methods. Cleanup blocks, `rusty_monitor`, and the generated-test module `rusty_tests`
are excluded. Instrumented builds disable rustc's incremental query cache.
The supplied runtime writes synchronized block lines of `test_id function_id block_id`;
trace IDs are derived from crate and function names, not rustc definition indices.
Unavailable output is reported on stderr. The monitor is deliberately non-panicking
on I/O/lock errors; such errors mean the coverage run is incomplete and must not
be used as experimental data. A real production runtime and fitness feedback
remain to be integrated.

This small file-backed monitor is isolated from the existing Java/Redis runtime.
It does not change PostgreSQL experiment storage. The serverless-storage decision
is recorded separately in the [roadmap](../../ROADMAP.md).

## Remaining work

Extend the supported type/ownership model and support more library targets.
Fixed-target selection and bounded DynaMOSA use measured integer arm fitness.
The Java implementation remains a source reference
only; see the [roadmap](../../ROADMAP.md).

## First branch-distance and fitness milestone

`make distance-example` analyzes and instruments a comparison fixture, executes
the same assertion-based test with and without instrumentation, and validates
the resulting distances and fitness values. For a nested goal, the reported
`(approach_level, raw_distance)` sequence is `(1,21), (1,2), (1,1), (0,5), (0,0)`.
Its normalized fitness strictly decreases to zero as inputs approach and reach
the target. This checks execution feedback, not a full search algorithm.

Supported numeric predicates are `==`, `!=`, `<`, `<=`, `>`, and `>=` on plain
integer locals/constants feeding a boolean switch. Copies and boolean negation
are followed across MIR blocks: each block's exit provenance is merged from all
its predecessors, and a local survives the merge only when every predecessor
agrees on its comparison. Operand values are captured at the comparison, before
later mutation or `StorageDead`, not reloaded at the switch; a comparison
defined in one block is snapshotted in that block for switches elsewhere.
Unmodeled writes/effects abandon provenance. Other boolean switches use
explicitly marked binary 0/1 feedback, including unsupported operand types.

Arithmetic is shared between the driver tests and the small std-only runtime.
Operands of every integer type that converts losslessly to `i128` (signed
`i8` through `i128` including `isize`, unsigned `u8` through `u64` including
`usize`; `u128` is excluded) are widened to `i128`; raw distances stay exact
`u64` integers and clamp at 2^32. No floating-point conversion occurs until
fitness normalization. The runtime verifies that the predicate agrees with the
actual switch outcome; inconsistent provenance falls back to binary feedback.

The MIR JSON adds boolean `branches` with source and true/false target blocks,
strategy, operator and negation, plus labeled CDG `requirements`. These are additive
fields in MIR schema version 1; the HIR JSON contract remains unchanged.
In addition to block records, traces now contain:

```text
branch test_id function_id source_block true_target false_target d_true d_false precise
```

`precise` is 1 for numeric comparison feedback and 0 for binary fallback. The
feedback parser validates record structure, distance bounds and outcomes. Per-test
repeated observations are minimized separately for each desired branch outcome.

The compiler-independent `feedback::branch_fitness` returns approach level, raw
distance, precision and `approach_level + d/(d+1)`. A directly evaluated predicate
has approach level zero. For an unevaluated predicate, only an unambiguous acyclic
chain of labeled boolean control prerequisites is currently supported. Ambiguous
dependencies, unobserved loops, mismatched targets, or missing/inconsistent traces
return `None`, not an invented fitness value. General CFG fitness, including
approach levels for unobserved integer arms, remains future work. Java is
retained only as a source reference.

### Integer switch arms

For an original MIR `SwitchInt` on an `i32` discriminant, the MIR report adds
`match_arms` with source block (`block`), target block and signed value. Only
explicit values whose target is unique within the switch and distinct from
`otherwise` are included. Shared targets, default edges, cleanup blocks and
other types have no arm distances. Normal block coverage is unchanged.
The field is additive in MIR schemas 1 and 2; older reports without it read as
an empty list.

The monitor records the absolute difference to **each** included value before
executing the original switch, including positive distances for arms not taken.
The largest possible distance is `u32::MAX`. Existing block and Boolean trace
records are unchanged.

```text
match test_id function_id source_block target_block distance
```

The engine reports directly observed arm fitness and uses it for fixed-target
selection and bounded DynaMOSA, but not for seeding. This measures MIR edges,
not arbitrary source-level pattern syntax.

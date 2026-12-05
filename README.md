# RustyUnit — native Rust workspace

Search-based unit-test generation for Rust, being modernized in small verified steps.
The active implementation is entirely Rust, using the single nightly pinned in
[rust-toolchain.toml](rust-toolchain.toml). No Java/Gradle or server process is
required for the modern pipeline.

## Active code

| Package | Location | Responsibility |
| --- | --- | --- |
| `rusty-unit-core` | [crates/core](crates/core/README.md) | Models, graphs, distances, trace parsing and fitness; no compiler internals |
| `rusty-unit-driver` | [compiler/driver](compiler/driver/README.md) | rustc callbacks, HIR/MIR adaptation and instrumentation |
| `rusty-unit-engine` | [crates/engine](crates/engine/README.md) | Native CLI, test execution and initial batch random search |

Only these packages belong to the root [Cargo workspace](Cargo.toml). The shared
lockfile is at the repository root; artifacts and example runs remain under
`compiler/driver/target`. The existing HIR/MIR analysis examples still work.

## Build and try

With rustup and a native linker installed:

```sh
make build
make test-driver
make search-example
```

`make search-example` runs the small library example with seed 42 and 64 candidates,
then prints the path to its run summary and archived tests. Each run uses a new
output directory. No original source files are modified. The run also saves
per-candidate coverage and available branch fitness in `evaluations.json`.

Additional targets: `make test-core`, `make analyze-example`, `make feedback-example`,
`make distance-example`, and `make mutation-example`. Use `make seeding-example`
or `make callable-seeding-example` to compare the seeding modes against random search,
and `make crossover-example`, `make selection-example`, or `make dynamosa-example` to compare against
constant seeding.
VS Code loads the root workspace; matching tasks are in
`.vscode/tasks.json`.

The engine targets standalone libraries or a selected workspace member with
cached registry or contained local dependencies. It generates tests for
crate-root free functions with i32 or supported public struct parameters,
public parsers taking one `&str`, accessible free functions taking an i32 and
a supported fieldless enum, and bounded inherent method sequences.
It also checks scalar instantiations of
simple generic free functions and constructs concrete generic named structs
for supported by-value consumers and inherent method sequences. Try
`make struct-example`, `make method-example`, `make borrow-example`,
`make generic-example`, `make generic-struct-example`, or
`make generic-method-example` for a generic impl with an associated return type.
Random search remains the default. The opt-in fixed-target mode uses branch
fitness between batches. The bounded `dynamosa` mode also activates dependent
Boolean goals as their prerequisites are covered and keeps a per-goal archive.
Generated tests do not infer assertions. The engine saves the validated typed
programs in `test-cases.json`. References are limited to scoped loans and
reborrows of supported structs. Reference returns and arbitrary method chains
remain future work.
See the [engine guide](crates/engine/README.md) for limits, logs, replay, timeouts
and output details.

## References and remaining work

The historical Java and 2022 compiler source references under `legacy/` have
been retired after verifying operator, typed-IR, instrumentation, and DynaMOSA
parity for the modern subset; they remain recoverable from Git history.
`evaluation/` and `experiments/` are historical research assets, not active
workspace packages. The [roadmap](ROADMAP.md) records the completed migration,
future crate-coverage extensions, and the deferred decision about serverless
experiment storage.

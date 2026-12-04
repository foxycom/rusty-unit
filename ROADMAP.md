# RustyUnit modernization

Work in small, independently verifiable milestones. Preserve the 2022 compiler
implementation and the Java implementation as references. The active development
workspace is the root `Cargo.toml`; do not reconnect Java as a production runtime.

## Accepted direction: native Rust engine

Use Rust as the only implementation language of the modern pipeline and use the
same pinned nightly for all active crates. No JDK, Gradle, or database server is
required for the current modern build/tests. Historical toolchain selectors stay
with the reference projects and are not active workspace members.

Target architecture:

- `rusty-unit-core` (`crates/core`): shared models, reports, graph algorithms,
  distance arithmetic, trace parsing, and fitness; no compiler-internal APIs.
- `rusty-unit-driver` (`compiler/driver`): the only consumer of `rustc_private`;
  compiler callbacks, HIR/MIR adaptation, and instrumentation.
- `rusty-unit-engine` (planned): CLI, typed test cases, generation/search, Cargo
  execution, archives and result management. Keep compiler execution in a separate
  process and retain versioned interchange data for reproducibility/debugging.

The engine does not exist yet. Do not equate the current smoke generator with a
production random-search or DynaMOSA implementation.

## Compiler pipeline

- [x] Pinned modern compiler driver, argument/sysroot handling, and smoke tests.
- [x] Opt-in HIR export for a limited subset, retaining the Java JSON contract.
- [x] Human-readable HIR report from the same internal model.
- [x] Read-only MIR export with basic blocks, terminators, and typed CFG edges.
- [x] Control-dependence analysis with explicit exit/unwind/nontermination policy.
- [x] Opt-in normal-flow block instrumentation and execution-feedback smoke test.
- [x] First i32 comparison distances and fitness for unambiguous acyclic CDG prerequisite chains.
- [ ] Extend distance provenance across MIR blocks and support additional numeric types/match targets.

## Native engine migration

- [x] Extract the compiler-independent core without changing behavior or formats.
- [x] Root workspace, shared dependency resolution, same modern nightly, and CI/editor setup.
- [ ] Rust CLI and execution layer for free functions with i32 parameters.
- [ ] Seeded, budget-limited random search with a coverage archive and saved tests.
- [ ] Typed test-case IR: structs, methods, references, ownership and generics.
- [ ] Port mutation, crossover, seeding and DynaMOSA against reference fixtures.

Preserve Java sources and useful reference tests until the corresponding Rust
functionality is verified. Do not delete the old implementation during extraction.

## Deferred decision: serverless experiment storage

Revisit whether PostgreSQL is necessary for experiment execution. The desired
outcome is running experiments without managing a separate database server.
Evaluate an embedded database such as SQLite versus structured result files,
including concurrency, reproducibility, querying, and export of existing results.
This is an open decision, not an instruction to replace PostgreSQL immediately.

The legacy runtime also uses Redis for execution traces. Replacing PostgreSQL
alone would not remove all server dependencies: trace transport/storage must be
considered separately when implementing a fully serverless execution mode.

## Privacy and publication

Keep `latex/`, `publishing/`, and historical thesis locations out of Git. The
local history has been rewritten; a private backup is stored outside this repo.
Do not fetch old document-bearing history into a new publication repository or
push to an existing remote without deliberately handling its old history.

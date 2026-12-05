# RustyUnit modernization

Work in small, independently verifiable milestones. Preserve the 2022 compiler
implementation and the Java implementation under `legacy/` as references. The active development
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
- `rusty-unit-engine` (`crates/engine`): CLI, generation/search, Cargo
  execution, archives and result management. Keep compiler execution in a separate
  process and retain versioned interchange data for reproducibility/debugging.

The engine now has a restricted batch random-search baseline for crate-root free
functions with i32 or supported public struct parameters. It is not a DynaMOSA implementation or a complete
replacement for the old generator's typed test-case model.

## Compiler pipeline

- [x] Pinned modern compiler driver, argument/sysroot handling, and smoke tests.
- [x] Opt-in HIR export for a limited subset, retaining the Java JSON contract.
- [x] Human-readable HIR report from the same internal model.
- [x] Read-only MIR export with basic blocks, terminators, and typed CFG edges.
- [x] Control-dependence analysis with explicit exit/unwind/nontermination policy.
- [x] Opt-in normal-flow block instrumentation and execution-feedback smoke test.
- [x] First i32 comparison distances and fitness for unambiguous acyclic CDG prerequisite chains.
- [x] Extend branch-distance provenance across MIR blocks.
- [x] Support additional integer operand types for branch distances.
- [ ] Instrument integer `match` switches with per-arm distances.

## Native engine migration

- [x] Extract the compiler-independent core without changing behavior or formats.
- [x] Root workspace, shared dependency resolution, same modern nightly, and CI/editor setup.
- [x] Rust CLI and execution layer for crate-root free functions with i32 parameters.
- [x] Seeded, sample-budget-limited batch random search with a coverage archive and saved tests.
- [x] Typed test-case IR v1: scalar literals, value IDs, signatures, calls, result binding, validation and engine lowering.
- [x] Named struct construction and one-time by-value use in the typed IR and engine (public root structs, i32/bool fields).
- [ ] Associated functions and methods with explicit receiver metadata.
- [ ] Shared/mutable references, moves, scopes and ownership-aware generation.
- [ ] Generic instantiation and trait-bound handling.
- [ ] Port mutation, crossover, seeding and DynaMOSA against reference fixtures.

## Next milestones and acceptance criteria

### 1. Named structs — implemented bounded milestone

Extend the signature catalog and IR with local non-generic named structs and
field initialization. Start with crate-root structs whose fields are public;
unsupported visibility/module cases must be explicitly skipped, not guessed.
Generate a Point from scalar fields, pass it once by value to a free function,
execute/instrument the generated test, and retain it when it adds coverage.
Validate field names/types and reject use after consuming a non-Copy value.
Keep the current primitive search and serialization regression tests passing.
Verified by field/move validation and a real instrumented search. Try `make struct-example`.

### 2. Associated functions and methods — next implementation step

Export inherent impl items from HIR and distinguish static calls, by-value self,
`&self`, and `&mut self`. Acceptance: construct via `Point::new`, invoke a read
method and then a mutation method in one compiled/executed test. Trait methods,
generic impls and cross-module/private access remain separate scope extensions.

### 3. References and ownership

Model borrow provenance and lifetimes/scopes explicitly; scalar Copy behavior
must not be applied to arbitrary structs. Acceptance fixtures include valid
shared borrows, a mutable borrow after shared uses end, consuming a value, and
rejected overlapping mutable/shared borrows and use-after-move. Compare those
fixtures against rustc; the IR validator is not a replacement Rust borrow checker.

### 4. Generics and traits

Resolve supported concrete instantiations using compiler facts and trait bounds,
not textual substitutions. Start with one generic free function, then generic
structs/impls. Include both satisfied and unsatisfied-bound fixtures and report
unsupported constraints. Do not silently erase type parameters or lifetimes.

### 5. Search operators and DynaMOSA

Implement mutation of typed inputs/statements with validation after every change,
then type-safe crossover and constant/callable seeding. Compare against seeded
random search under identical candidate budgets. Only then add dynamic target
selection, non-dominated sorting and DynaMOSA's archive/selection logic.
Acceptance includes deterministic small-fixture runs, valid emitted tests and
reference operator cases captured from Java before retiring those components.

### Parallel work / limits

Integer match-arm distances and richer CFG fitness remain independent compiler
tasks. Automatic assertion/oracle inference is not part of the current milestones.
The engine constructs supported structs and then makes a single SUT call;
it does not yet synthesize arbitrary method/borrow chains. IR support for scalar
result chains remains a foundation rather than a general search policy. The derived
`test-cases.json` is versioned separately from existing HIR/MIR/summary formats.

Java and old compiler references are isolated under `legacy/`, never loaded by
the active workspace. Root make targets build Rust only; the obsolete upstream
compiler submodule and abandoned writer have been removed. Retire remaining
reference components as their rules are captured by modern tests; see `legacy/README.md`.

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

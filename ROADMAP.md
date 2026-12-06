# RustyUnit modernization

Work in small, independently verifiable milestones. Historical Java and 2022
compiler references have been retired after parity verification and remain
recoverable from Git history. The active development workspace is the root
`Cargo.toml`; do not reconnect Java as a production runtime.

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

The engine has a restricted batch random-search baseline for crate-root free
functions with i32 or supported public struct parameters and bounded inherent
method sequences with scoped borrows. Its opt-in DynaMOSA mode is bounded and
does not replace the full legacy typed test-case model or search policy.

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
- [x] Instrument explicit `i32` match arms with unambiguous successor blocks.

## Native engine migration

- [x] Extract the compiler-independent core without changing behavior or formats.
- [x] Root workspace, shared dependency resolution, same modern nightly, and CI/editor setup.
- [x] Rust CLI and execution layer for crate-root free functions with i32 parameters.
- [x] Seeded, sample-budget-limited batch random search with a coverage archive and saved tests.
- [x] Typed test-case IR v1: scalar literals, value IDs, signatures, calls, result binding, validation and engine lowering.
- [x] Named struct construction and one-time by-value use in the typed IR and engine (public root structs, i32/bool fields).
- [x] Associated functions and methods with explicit receiver metadata for the supported subset.
- [x] Shared/mutable references, moves, lexical scopes and reborrows in bounded inherent method sequences.
- [x] One compiler-checked scalar instantiation per supported generic free function.
- [x] Bounded generic named structs with compiler-resolved fields and by-value consumers.
- [x] Bounded generic inherent impls and concrete associated type projections.
- [x] Implement bounded mutation, crossover, seeding and DynaMOSA with native fixtures.
- [x] Report directly observed integer arm fitness.
- [x] Use integer arm fitness for fixed-target selection.
- [x] Extend DynaMOSA activation to unambiguous integer arm prerequisites.
- [x] Format generated Rust tests before export.
- [x] Generate tests for callable parsers with one shared string argument.
- [x] Verify remaining legacy operator and search parity before retiring the references.

## Next milestones and acceptance criteria

### Resume checkpoint and working rules

The bounded DynaMOSA milestone (5f) is complete. The driver now exports and
instruments explicit `i32` arms with unique successors; the smoke test verifies
signed and extreme values, non-taken arms, and unchanged results with and
without instrumentation. Candidate reports and fixed-target selection now use
directly observed arm fitness. A nine-candidate, equal-seed fixture verifies that
the measured distance selects the parent of an archived arm-covering offspring.
DynaMOSA also activates goals through unambiguous mixed Boolean/arm chains;
the engine fixture verifies that an observed arm unlocks its nested Boolean
goals, while the default edge does not. Archived test modules are formatted
separately and replayed without instrumentation. Resume with broader crate inputs.
The bounded legacy-parity audit is complete and the old reference trees are
retired. The active checkpoint is now real-crate diagnostics and replay:
inspect `skipped.json` before widening generation, and use
`archive-import.json` to distinguish explicit behavior checks from
coverage-only cases and replay exported modules in the original workspace.
The primitive demo still
archives four tests covering seven normal-flow blocks; the separate struct demo
archives three tests covering six normal-flow blocks (seed 42, 64 candidates).
These are regression fixtures, not a claim about arbitrary crates or a required
test count for future milestones. Use `make dynamosa-example` alongside the
seeding, mutation, method, borrow and generic demos.

For every implementation slice:

1. Read the current workspace and Git status; preserve unrelated changes and any
   newer compiler work. The root Cargo workspace is the authority for active code.
2. Specify the supported subset and failure/skip behavior before adding it. Do not
   turn unknown types, visibility, lifetimes or receiver modes into guessed facts.
3. Implement a small vertical slice with compiler-independent models in core,
   compiler queries/adaptation in driver, and sampling/execution policy in engine.
4. Verify focused cases, then the affected workspace regressions and CLI example.
   Keep source-preservation, deterministic-seed, timeout, panic filtering and
   uninstrumented archive-verification tests intact.
5. Update schema versions, docs and this roadmap together. Commit a verified
   checkpoint; do not mark a whole feature complete after metadata-only support.
6. Review whether an old reference component is now redundant; remove it only
   after its required behavior is represented by modern tests (see retirement
   gates below). Never add Java back as a build/runtime dependency.

### 1. Named structs — implemented bounded milestone

Extend the signature catalog and IR with local non-generic named structs and
field initialization. Start with crate-root structs whose fields are public;
unsupported visibility/module cases must be explicitly skipped, not guessed.
Generate a Point from scalar fields, pass it once by value to a free function,
execute/instrument the generated test, and retain it when it adds coverage.
Validate field names/types and reject use after consuming a non-Copy value.
Keep the current primitive search and serialization regression tests passing.
Verified by field/move validation and a real instrumented search. Try `make struct-example`.

### 2. Associated functions and methods — implemented bounded milestone

Export inherent impl items from HIR and distinguish static calls, by-value self,
`&self`, and `&mut self`. Acceptance: construct via `Point::new`, invoke a read
method and then a mutation method in one compiled/executed test. Trait methods,
generic impls and cross-module/private access remain separate scope extensions.
The opt-in catalog preserves the legacy HIR output, and IR v3 represents
receiver access explicitly while continuing to read v1/v2. The engine executes
and archives the same generated constructor/read/update/read/finish sequence;
tests verify original block identities, ordered method entry, fixture-observed
mutation and rerun the archive without instrumentation.

#### 2a. Export and inspect inherent-call metadata

- Start with non-generic inherent impls on the already supported crate-root local
  named structs. Inspect the pinned compiler's actual APIs before adapting code.
- Export associated path, owner type, parameter and return types, visibility,
  source context and receiver mode: no receiver / owned self / shared self /
  mutable self. Do not infer the receiver from its textual parameter name.
- Initially exclude trait impls, generic impls, unsafe/async methods, escaping
  reference returns and unsupported argument types with explicit diagnostics.
- Keep primitive/struct HIR and MIR fixtures valid. If the interchange contract
  changes, version it and document how old output is handled rather than silently
  reinterpreting a payload.
- Acceptance: inspect metadata for `Point::new(i32) -> Point`, `read(&self) -> i32`,
  `update(&mut self, i32) -> ()` and `finish(self) -> i32`; negative fixtures cover
  private/unsupported methods and ensure they are not offered as callable targets.

#### 2b. Extend typed IR and validation

- Represent associated calls and receiver access explicitly, not as arbitrary
  Rust snippets or a method-name suffix added to a free-function signature.
- Bind a constructor's owned result and allow later statements to reference that
  value. Check owner type, argument types/counts and result compatibility.
- Owned self consumes a value; a second use must fail before rendering. Shared
  and mutable receiver calls must not consume it.
- For this slice, receiver borrows last only for the call and methods cannot
  return references. Do not confuse this bounded model with general lifetime or
  stored-reference support, which belongs to milestone 3.
- Acceptance: valid constructor/read/update/read/finish sequence renders and
  compiles; wrong owner, missing receiver, duplicate move and reuse after finish
  are rejected. Compare negative ownership fixtures against rustc diagnostics.

#### 2c. Execute a method sequence end-to-end

- Add a separate engine example and deterministic generation policy for a small
  constructor/method sequence. Keep existing single-call search as a baseline.
- Extend MIR export and instrumentation to the supported associated bodies;
  exclude the runtime/generated test modules and preserve original block IDs.
- Test per-test feedback for constructor, reader and mutator, not only that the
  final Cargo command exits successfully. A mutating call must visibly affect
  later behavior in the fixture, using fixture assertions as the test oracle.
- Run and verify archived output without instrumentation, with no monitor files
  or helper calls remaining. Preserve the user's original crate byte-for-byte.
- Completion gate: the advertised constructor/read/update sequence is actually
  generated, executed, measured and archived. Only then mark milestone 2 complete.

### 3. References and ownership — implemented bounded milestone

- **3a — Shared reference arguments.** Export short-lived `&Self` parameters
  from inherent methods, recording the source value for each generated loan.
  The engine compiles and measures a shared comparison on two instances.
- **3b — Exclusive mutable reference arguments.** Export `&mut Self`, reject
  overlapping accesses, and verify a mutation after the shared scope ends.
- **3c — Stored references and reborrows.** IR v4 carries lexical scopes and
  source bindings. Nested scopes can borrow again from a stored reference;
  leaving a scope releases its loans. The real search fixture observes state
  changes and the archive passes without instrumentation. IR tests and rustc
  counterexamples cover conflicting accesses, out-of-scope references and use
  after move.

Scopes are conservative: borrowing lasts until the declaring scope ends, not
the last use, and references are not allowed to escape or appear as method
results. The IR validator is not a replacement for rustc's borrow checker.
Structs remain non-Copy in the IR until compiler facts support relaxing that
rule. Reference-return chains and generic lifetime relationships remain out
of scope.

### 4. Generics and traits

Resolve supported concrete instantiations using compiler facts and trait bounds,
not textual substitutions. Start with one generic free function, then generic
structs/impls. Include both satisfied and unsatisfied-bound fixtures and report
unsupported constraints. Do not silently erase type parameters or lifetimes.

- **4a — Implemented: generic free functions with one scalar instantiation.**
  Try i32 then bool, prove each candidate's simple trait bounds with rustc,
  and select at most one type per definition. IR v5 records the chosen type
  and signature. `make generic-example` generates, measures and archives
  `measure::<i32>`; a driver fixture and rustc reject `measure::<bool>`.
  The coverage identity is the definition, not an individual monomorphization.
- **4b — Implemented: bounded generic named structs.** The catalog records
  compiler-checked `i32`/`bool` instantiations and scalar fields of named
  crate-root structs, plus monomorphic by-value consumers. IR v6 keeps the
  concrete types distinct and never infers Copy. The generic struct example
  instruments, measures and archives both instantiations; fixtures reject
  unsatisfied bounds, unsupported fields, type mismatches and reuse after move.
- **4c — Implemented: bounded generic inherent impls and associated types.**
  Prove impl and method bounds for the same finite scalar catalog and resolve
  method projections with rustc. IR v7 retains the concrete receiver type.
  The example exercises constructor, shared read, mutable update and owned
  finish; unsupported projections and unproven types are not sampled. Generic
  method MIR coverage identifies the definition, not separate monomorphizations.
  Trait methods as direct targets, arbitrary generic types and recursive
  constructor expansion remain outside this subset.

### 5. Search operators and DynaMOSA

- **5a — Implemented: scalar mutation.** Each target starts with the same seed
  program as random search, then mutates one typed literal per visit. Integers
  take a bounded neighbor step and booleans flip; statement structure stays
  unchanged. Each mutant validates and counts against the same candidate budget.
  `make mutation-example` compares coverage and failures against the baseline.
  This is a batch mutation baseline, not a port of Java's Gaussian integer delta
  or a feedback-guided search.
- **5b — Implemented: statement insertion/removal.** Insert a self-contained
  fragment with fresh IDs, or delete an instruction and the transitive users
  of its result. Keep scope delimiters and the primary target, validate the
  edited IR, and bound growth to 256 statements. Compare with both existing
  modes using `make mutation-example`.
- **5c — Implemented: bounded constant and constructor/callable seeding.**
  The opt-in constant policy tries compiler-resolved `i32` comparison
  constants and representable neighbors in existing typed input slots. At seed
  42 and 12 candidates, `make seeding-example` covers 6/6 normal-flow blocks
  versus 5/6 for random search on the rare-equality fixture. The opt-in callable
  policy can bind one static factory result and move it into a matching
  by-value consumer, including an exact concrete generic type.
  `make callable-seeding-example` covers 9/9 normal-flow blocks with either
  seeding policy versus 7/9 with random search at the same seed and budget.
- **5d — Implemented: bounded validated crossover.** Splice a prefix and an
  independent suffix from two earlier candidates for the same target. Reject
  split scopes, missing definitions and programs exceeding 256 statements;
  preserve the primary call and revalidate types and ownership. On rejection,
  use the constant-seeding candidate at the same budget position, without a
  retry. Both parents and the resulting call order are recorded on success.
  At seed 42 and 24 candidates, `make crossover-example` covers 8/8
  normal-flow blocks versus 7/8 with constant seeding alone; the additional
  block requires two distinct calls in one test.
- **5e — Implemented: per-candidate evaluation and fixed-target selection.**
  `evaluations.json` schema 1 records measured block
  coverage and available branch fitness separately from test outcomes. Missing
  fitness is not zero. Failed or incomplete batches retain statuses and logs
  without publishing fitness. The opt-in fixed-target mode evaluates multiple
  batches and selects parents using a preference front and non-dominated sorting.
  At seed 42 and 32 candidates, `make selection-example` covers 7/7 normal-flow
  blocks versus 6/7 with constant seeding. The new block comes from an offspring
  selected using measured fitness at a nested comparison.
- **5f — Implemented: bounded DynaMOSA.** Activate supported Boolean goals
  from measured prerequisite outcomes; exclude unknown, ambiguous and cyclic
  chains. Use preference and Pareto fronts with subvector dominance to choose
  parents, and keep the shortest passing test per covered goal. Export and
  replay the representatives plus any additional tests needed to preserve block
  coverage. At seed 42 and 32 candidates, `make dynamosa-example` covers 7/7
  normal-flow blocks and all four supported outcomes, versus 6/7 blocks with
  constant seeding. The fixed-target comparison also covers 7/7 blocks.

The bounded mode also supports directly measured integer arms and unambiguous
mixed prerequisite chains. The nine-candidate mixed fixture verifies gated
activation, fitness-based parent selection and uninstrumented archive replay.
The bounded mode does not imply full Java parity: scalar offspring stay within
the existing per-callable policy and unsupported CFGs remain outside dynamic
activation. Keep comparisons against seeded random search under identical
candidate budgets.
Acceptance includes deterministic small-fixture runs, valid emitted tests and
reference operator cases captured from Java before retiring those components.

Port in this order: scalar mutation; statement insertion/removal with dependency
repair; constructor/callable and constant seeding; validated crossover; selection
and non-dominated sorting; dynamic target activation and DynaMOSA. Add hard
evaluation/length/time budgets and retain RNG state/seed semantics. A compiler
rejection or timeout must be counted/reported, never retried indefinitely without
consuming budget. Compare algorithms under the same budgets and record both
coverage and failure/incomplete-feedback counts. Do not present the current batch
random search as an evolutionary or branch-fitness-guided implementation.

### Reference retirement gates (Java and old compiler)

There are already no Java/Gradle/JDBC/Redis dependencies in the active workspace.
The legacy Gradle dependency/build files, settings and JDK selector were removed;
do not restore them to run the modern project. The references are available
only in Git history, not as an alternate supported application.

- **Parity audit completed:**
  - Constructor, receiver, borrow/reborrow, generic bound, mutation, seeding,
    crossover, selection, and bounded DynaMOSA rules are represented by modern
    tests for the supported subset.
  - Intentionally out of scope for migration parity: enums, direct trait-impl
    targets, float/char/unsigned switch tracing, MIR testability rewrites,
    Gaussian integer deltas, variable-replacement-on-delete, probabilistic rank
    bias, and cross-parent `satisfyParameters` rebinding.
  - Completed modern parity checks: explicit unit checks for `approach_level > 0`
    branch fitness (`crates/core/tests/distance.rs`) and multi-goal archive
    replacement/tie-breaking (`crates/engine/src/dynamosa.rs`).
- **Retired:** both the 2022 compiler reference (`legacy/compiler/`) and the Java
  reference tree (`legacy/java/` and `legacy/README.md`) have been removed after
  verifying parity for the intended modern subset; both remain recoverable from
  Git history. `experiments/` and `evaluation/` stay preserved as separate
  research assets.
- For every removal: search active source, build/CI/editor configuration, docs and
  tests for the old path; update links, run modern checks, and describe exactly
  what was removed. Original source remains recoverable from Git; do not retain
  duplicate hidden backup trees inside the repository or rewrite history again.

### Test organization and regression gates

- `crates/core/tests/test_case.rs` and `struct_case.rs`: typed program validation,
  field checking, Copy scalars and conservative struct moves.
- `crates/core/tests/associated_case.rs`: static, shared, mutable and owned
  receiver checking, Rust rendering and invalid method calls.
- `crates/core/tests/borrow_case.rs`: lexical loan tracking, reborrows and
  invalid ownership transitions.
- `crates/core/tests/generic_case.rs`: type argument validation and concrete
  generic call rendering.
- `crates/core/tests/generic_struct_case.rs`: concrete field/type checking and
  conservative moves of generic named structs.
- `crates/core/tests/generic_method_case.rs`: exact concrete receiver matching
  and ownership for methods from a generic impl.
- `crates/engine/tests/search.rs`: real Cargo execution, original-source integrity,
  seeded reproducibility, failed-test exclusion, process-group timeout, IR output,
  archive verification and compiler rejection of non-Copy reuse.
- `compiler/driver/tests/smoke.rs`: compiler argument/sysroot handling, original
  HIR contract/report, MIR CFG/CDG policies, instrumentation and execution feedback.
  Focused associated-call and generic fixtures are in separate smoke modules.
- `crates/engine/tests/search/mutation.rs`: equal budgets, deterministic
  lineage, exact literal changes, structural edits, and archive replay.
- `crates/engine/tests/search/seeding.rs`: versioned constant export, a
  reproducible equal-budget comparison, unchanged unseeded draws, and archive
  replay. Factory tests check actual call order, exact concrete types, and move
  validation.
- `crates/engine/tests/search/crossover.rs`: equal budgets, deterministic
  two-parent lineage and fallback, actual call order, and replay of an archived child.
- `crates/engine/tests/search/evaluation.rs`: actual nested-branch fitness,
  unknown goals, compiler rejection and incomplete execution reports.
- `crates/core/tests/selection.rs` and `crates/engine/tests/search/selection.rs`:
  stable preference and Pareto fronts, exclusion of failed parents, and measured
  fitness changing parent selection in an equal-budget run.
- `crates/core/tests/dynamic_targets.rs` and `crates/engine/tests/search/dynamosa.rs`:
  gated activation, conservative exclusion, replacement by a shorter measured
  test and uninstrumented replay of the archived representatives.
- `crates/core/tests/structural_edit.rs`: fresh IDs on insertion, cascading
  removal of dependent statements, and crossover with closed scopes and dependencies.
- Validate with `cargo fmt --all --check`, `make build`, and `make test-driver`.
  Re-run the primitive, struct, method, borrow, generic, generic-struct and
  generic-method and mutation CLI examples when generation/execution
  changes. Never equate a pure serialization snapshot with a
  successful generated-code compilation and instrumented execution.

### Parallel work / limits

**Generated test formatting — implemented.** The archive exports standalone
modules under `generated-tests/`, keyed by their original source paths.
Only generated code is formatted. The engine verifies the formatted archive
without instrumentation; the method integration test also checks the exported
module with `rustfmt --check` and verifies the unchanged original-source prefix.

Other integer switch types, shared/default targets and richer CFG fitness
remain outside the initial match-arm scope. Automatic assertion/oracle inference
is not part of the current milestones.
The engine constructs supported structs for single SUT calls and can generate a
bounded inherent method sequence with scoped borrows. It does not synthesize
arbitrary method/borrow chains. IR support for scalar
result chains remains a foundation rather than a general search policy. The derived
`test-cases.json` is versioned separately from existing HIR/MIR/summary formats.

All legacy Java and 2022 compiler reference trees have been retired and removed
from the repository (recoverable from Git history). Root make targets build Rust
only; `experiments/` and `evaluation/` remain separate non-workspace research
assets.

## Using RustyUnit on other crates

The CLI can analyze, generate and replay tests for a standalone library or one
selected workspace member, with supported signatures, cached registry
dependencies, contained local path dependencies, and explicitly selectable
Cargo features. It reuses the copied lockfile for analysis, execution and replay
without updating it. Driver-only HIR/MIR export can be used separately from
generation. For broader use, prioritize:

1. Workspace package selection and contained local paths are implemented.
   Keep binary targets and primary build scripts as separate extensions.
2. Use the versioned skip report to select one new callable family at a time.
   The report distinguishes API exclusions, discarded instantiations and
   method-sequence selection, and notes when an older driver supplied no
   diagnostics. Existing HIR and summary formats remain compatible.
3. Use the verified archive's import manifest to map modules back to the
   source tree and reproduce the Cargo configuration. Coverage-only tests are
   listed separately from explicit behavior checks; assertions are not inferred.

### Evaluation corpus smoke run

The archive-formatting milestone tried all seven checked-in evaluation packages
without changing their sources. The engine rejected `gamie`, `humantime`,
`lsd`, `quick-xml`, `tight`, and `toycrate` at its dependency/feature check.
It rejected `time` earlier at the copy step because of the internal license
symlinks in `time-macros`. The current corpus also has legacy monitor modules;
`lsd` and `tight` additionally need binary-target support.

Standalone excerpts verified generation, formatting, and uninstrumented replay
against corpus code, not against the complete benchmark packages. At seed 42
and 64 DynaMOSA candidates each, the three `time` year utilities replayed six
archived tests with 22/22 normal-flow blocks covered. The standalone
`toycrate` `alohomora` function replayed four tests with 17/20 blocks covered.

### Current crates.io releases

The historical corpus was kept unchanged. With registry dependency support,
the unmodified releases `gamie 0.14.0`, `humantime 2.4.0`, `quick-xml 0.42.0`,
and `time 0.3.55` reached HIR/MIR export with their default features, but none
exposed an eligible callable at that checkpoint. `lsd 1.2.0` is blocked by
its primary build script, and `tight 1.0.1` has no library target. The registry
returned 404 for `toycrate`; keep the local fixture. A registry-backed
integration test verifies generation and replay without lockfile changes.

Explicit feature selection was also tried on the same releases:
`gamie --features connect_four,tictactoe`,
`quick-xml --features serialize`, and `time --features parsing,formatting`.
Cargo resolved the requested features and all three exported MIR. The latter
two exported nine and six bodies respectively, up from six and three; none
offered an eligible test target at that point.

The parser milestone verified the unchanged `humantime 2.4.0` release with
module-qualified calls, IR v8 string literals and discarded opaque results.
With DynaMOSA, seed 42 and 96 candidates, `parse_duration`, `parse_rfc3339` and
`parse_rfc3339_weak` yielded 13 archived tests and 150/179 covered normal-flow
blocks among selected bodies. All archived tests passed without instrumentation.
Valid and invalid inputs were exercised; the run did not infer correctness
assertions or generate new strings from branch fitness.

The [function-specific corpus](experiments/humantime-corpus.json) improves that
same seed-42, 96-candidate run to 171/179 blocks. All 21 additional blocks are
in `date::parse_rfc3339_weak`, no previously covered block was lost, and all
28 archived tests passed uninstrumented replay. The built-in corpus remains
the default for unlisted parser paths.

The [explicit expectations](experiments/humantime-expectations.json) verify
six documented success/error cases across the three parsers on the unchanged
release. All six were exported and replayed without instrumentation. Passing
explicit checks are retained even without additional coverage, and failed
checks stop the run.

IR v10 adds exact `Result<Duration, _>` success-payload checks. On the unchanged
`humantime 2.4.0` release, the corpus checks `1h 30m = 5400s` and
`1.5s = 1s + 500000000ns`, alongside the existing variant checks. Both values
passed instrumented execution and uninstrumented replay. Raising the expected
nanoseconds by one failed the run and produced no successful archive. Other
payload types and inference of expected values remain outside this slice.

The [Quick-XML corpus](experiments/quick-xml-expectations.json) verifies
`quick-xml 0.42.0` with default features (DynaMOSA, seed 42, budget 48).
Both explicit `escape::unescape` result-variant checks passed. The run covered
41/53 normal-flow blocks among selected bodies and replayed all seven archived
tests without instrumentation. The generated monitor stays private so the
crate's `deny(missing_docs)` policy can remain enabled.

On the unchanged `time 0.3.55` release, IR v11 supports calls to
`util::days_in_month` and `util::days_in_year_month` with a compiler-approved
`Month` variant and an `i32`. At the same seed and budget, all 48 candidates
passed and both archived tests replayed without instrumentation. Coverage was
4/4 normal-flow blocks **in the two selected bodies**, not in their dependency
`time-core`. The inputs are limited to named unit variants of a local enum;
there is no general enum generator or return-value oracle.

### Reproducing the four release runs

Use the unpacked releases `quick-xml-0.42.0`, `time-0.3.55`,
`humantime-2.4.0` and `gamie-0.14.0` with their original lockfiles and cached
Cargo dependencies. With `jq` and Git installed, run:

```sh
CARGO_NET_OFFLINE=true make real-crates CRATES_DIR=/path/to/unpacked-releases
```

The [runner](experiments/real-crates.sh) uses DynaMOSA at seed 42 with
budgets of 48, 48, 96 and 2 candidates respectively. It enables `tictactoe`
for `gamie`; the other runs use default features. Its combined
`replay-report.json` (schema 2) records versions, exercised targets, both
aggregate and per-function block coverage, and how many archived tests passed
without instrumentation. Each run also retains
the raw diagnostics and the archive import manifest.

The manual [Real crate replay workflow](.github/workflows/real-crates.yml)
fetches checksum-pinned release archives and their locked dependencies, runs
the same Make target offline, and uploads the combined report. Failed checks,
missing archived expectations or replay failures fail the job. Measured
coverage is reported, not used as a CI threshold.

| Release | Normal-flow blocks in selected bodies | Uninstrumented replay |
| --- | ---: | ---: |
| Quick-XML 0.42.0 | 47/55 | 7 passed |
| Time 0.3.55 | 41/56 | 30 passed |
| Humantime 2.4.0 | 171/179 | 28 passed |
| Gamie 0.14.0 (Tic-Tac-Toe) | 16/19 | 2 passed |

The [Quick-XML checks](experiments/quick-xml-expectations.json) assert that
`unescape("a &amp; b")` returns the exact text `a & b`, not just `Ok`.
They also check that `unescape(escape(s))` returns `s` for two explicit inputs.
IR v14 records the round trip, using the compiler-checked string-literal
instantiation of the generic encoder.
The runner exports a patch from the verified archive against a fresh
Quick-XML copy, checks and applies it with Git, and requires the same archive
IDs to pass with no compiler wrapper. The combined report records this import
replay separately.

The [gamie checks](experiments/gamie-repeated-move-checks.json) exercise
`Game::new()` and two calls to `Game::put` on the same board. The first move
must succeed; a second move on the same square must return
`Error::PositionOccupied`. IR v15 records this bounded scenario, including
explicit positions for the center and a corner. The compiler verifies the
constructor, mutable receiver signature, error type, and public re-exports.

The [Time checks](experiments/time-enum-method-checks.json) keep the two
February assertions and also pin `Month::next(December)` to January and
`Month::previous(January)` to December, plus the Sunday → Monday and
Monday → Sunday transitions on `Weekday`. The compiler verifies the return
types. IR v13 stores the exact text and variant assertions, which are kept
in the archive even when they add no new block coverage. Borrowed receivers,
trait methods and wider return-value support remain separate.

Time's block total grows from 6 to 56 because the run now includes the
`next` and `previous` bodies on both `Month` and `Weekday`; the two totals
describe different sets of functions.

### Local enum sampling comparison

Run the [comparison script](experiments/compare-enum-sampling.sh) with the
same unpacked `time 0.3.55` release and cached dependencies:

```sh
make compare-enum-sampling CRATES_DIR=/path/to/unpacked-releases
```

The target runs offline. It compares DynaMOSA's `random` and `distinct` enum
policies at seed 42 with 48 and 96 candidates and seed 7 with 48 candidates.
Both policies receive the same six explicit checks. The output
`comparison.json` reports per-function block coverage, visits, and the number
of distinct enum input variants using the parameter position from MIR. The
runner rejects pairs with different target sets, per-target budgets, or
archived checks.

| Seed | Candidate budget | Random blocks | Distinct blocks |
| ---: | ---: | ---: | ---: |
| 42 | 48 | 34/56 | 41/56 |
| 7 | 48 | 35/56 | 41/56 |
| 42 | 96 | 43/56 | 52/56 |

The four remaining blocks in the fully sampled Time transition methods are
not missing unit-test cases. In each of `Month::next`, `Month::previous`,
`Weekday::next`, and `Weekday::previous`, entry block `bb0` switches on
`discriminant(self)` and the only unobserved block is its `otherwise` target
`bb1`, whose MIR terminator is `Unreachable`. The explicit arms cover
discriminants 1–12 for `Month` and 0–6 for `Weekday`, exhausting the valid
receiver values. The reported denominator remains the raw normal-flow CFG
count for comparability; it does not claim that every CFG block has valid
inputs.

## Deferred decision: serverless experiment storage

Revisit whether PostgreSQL is necessary for experiment execution. The desired
outcome is running experiments without managing a separate database server.
Evaluate an embedded database such as SQLite versus structured result files,
including concurrency, reproducibility, querying, and export of existing results.
This is an open decision, not an instruction to replace PostgreSQL immediately.

The retired runtime used Redis for execution traces. The native runtime already
uses local files for traces; experiment storage is a separate scaling decision.

Before scaling beyond small local runs, decide between an embedded database and
versioned result files using concurrent writers, interrupted-run recovery,
query/export needs and reproducibility as criteria. The current native file-backed
prototype is not a final storage decision. Keep process-local runtime traces and
long-lived experiment results as separate interfaces, so neither the compiler nor
the search algorithm acquires a mandatory server dependency.

## Privacy and publication

Keep `latex/`, `publishing/`, and historical thesis locations out of Git. The
local history has been rewritten; a private backup is stored outside this repo.
Do not fetch old document-bearing history into a new publication repository or
push to an existing remote without deliberately handling its old history.

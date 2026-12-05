# Historical reference implementations — not active code

Nothing in this directory belongs to the active Cargo workspace or modern build.
The unused standalone source writer was removed; it remains recoverable from Git.
Java build/dependency metadata and its JDK selector have also been retired: only
the source/test references are needed for migration. The old runnable layout and
dependency versions remain recoverable from Git, not maintained as a second build.
Root `make` / `make build` builds Rust only. Do not initialize the old compiler
submodule or install Java/Gradle to work on the modern implementation.

- `compiler/`: the 2022 compiler adapter. Retained
  to reference richer HIR type/trait/generic handling and the original MIR
  instrumentation/testability transformations not yet covered by modern tests.
- `java/`: the original generator. Retained for typed test cases, ownership and
  borrowing rules, mutation, crossover, seeding and DynaMOSA/reference tests.

These are source references, not supported executable builds. Historical paths
inside them deliberately remain unchanged; their original layout can be recovered
from Git if needed. The uninitialized upstream compiler submodule pointer was
removed because the modern driver obtains compiler libraries from rustup.

Retire reference components as their behavior is captured by modern implementation
and tests. Remove the compiler reference after the required type/trait/generic and
instrumentation cases are migrated; remove Java after typed IR and search operators
including DynaMOSA are verified. No legacy component is a runtime dependency.

## Parity audit

### Old 2022 compiler (`legacy/compiler/`)

| Legacy reference | Modern coverage | Status |
| --- | --- | --- |
| `hir.rs`, `data_structures.rs`, `types.rs` | `compiler/driver/src/{hir,associated,generic,generic_struct}.rs`, `compiler/driver/tests/smoke.rs` | Covered for crate-root free functions, `&str` parsers (`Result`, `Result<Duration, _>`), non-generic & generic named structs (`i32`/`bool`), inherent methods (`self`/`&self`/`&mut self`/`&Self`/`&mut Self`), generic free functions & inherent impls with associated types |
| `traits.rs` | `compiler/driver/src/{generic,associated}.rs`, `smoke/generic.rs`, `smoke/generic_methods.rs` | Trait-bound proving (`i32`/`bool`) and associated type projection covered; direct trait-impl targets and super-trait catalogs remain intentionally out of scope |
| `mir.rs`, `monitor.rs` | `compiler/driver/src/{mir,branch,instrument}.rs`, `compiler/driver/runtime/monitor.rs`, `crates/core/src/{graph,distance,feedback}.rs` | Covered for normal-flow CDG, cross-block boolean provenance, integer comparison distances (`i32` & wider integers), and explicit `i32` match arms; float/char/unsigned switch tracing and MIR testability rewrites remain out of scope |
| `writer.rs` | `crates/core/src/test_case.rs`, `crates/engine/src/lib.rs` | Superseded and already removed from active paths |

No remaining acceptance case for the intended modern subset depends on `legacy/compiler/`.

### Java generator (`legacy/java/`)

| Legacy test / component | Modern coverage | Status |
| --- | --- | --- |
| `CDGTest.java` | `crates/core/src/graph.rs`, `crates/core/tests/dynamic_targets.rs` | Covered (virtual exit, unreachable/nonterminating exclusions, nested branches, acyclic chains) |
| `BasicBlockTest.java` | `crates/core/src/feedback.rs`, `crates/core/tests/distance.rs` | Direct distances covered; add explicit unit checks for `approach_level > 0` (`level + d / (d + 1)`) and zero-distance prerequisite guards |
| `FNDSImplTest.java`, `RankSelection.java` | `crates/core/src/selection.rs`, `crates/core/tests/selection.rs`, `crates/engine/src/selection.rs` | Preference fronts, Pareto fronts, and SVD covered; deterministic top-4 round-robin replaces probabilistic rank bias |
| `DefaultArchiveTest.java`, `DynaMOSA.java` | `crates/engine/src/dynamosa.rs`, `crates/engine/tests/search/dynamosa.rs` | Bounded per-callable DynaMOSA covered; add explicit unit check for multi-goal preservation and equal-length ID tie-breaking |
| `DefaultMutation.java`, `SeedOptions.java` | `crates/engine/src/{mutation,seeding}.rs`, `crates/engine/tests/search/{mutation,seeding}.rs` | Bounded `scalar-mutation` (±1), `structural-mutation` (insert + dependent removal), `constant-seeding`, and `callable-seeding` covered; Gaussian deltas and variable-replacement-on-delete are intentionally omitted |
| `SinglePointFixedCrossoverTest.java`, `TestCaseTest.java`, `AbstractStructTest.java`, `RefTest.java` | `crates/core/tests/{structural_edit,test_case,associated_case,borrow_case,generic_case,generic_struct_case,generic_method_case}.rs`, `crates/engine/tests/search/crossover.rs` | Covered for typed IR v1–v10, scoped borrows/reborrows, concrete generic structs/methods, and closed-scope crossover (`satisfyParameters` cross-binding intentionally omitted) |
| `Enum`, `Tuple`, `Array`, `Slice`, `Option`, `Vec`, `String`, `Float`, `Char`, `UInt` | `crates/core/src/test_case.rs` (`i32`, `bool`, `&str`, structs) | Explicitly outside the current bounded subset; tracked as future crate-coverage extensions |

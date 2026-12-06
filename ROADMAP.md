# RustyUnit roadmap

RustyUnit aims to turn an existing Rust library into a useful, reproducible
unit-test suite. Given a supported Cargo library, it finds inputs that exercise
different code paths, exports ordinary Rust tests and verifies that the tests
pass without instrumentation. The exported tests can be reviewed and
imported as a Git patch.

Coverage helps identify behavior worth exercising; it does not establish
correctness. RustyUnit distinguishes tests that exercise code from tests that
check an explicit result or property. It does not infer expected behavior from
the implementation under test.

## Current state

The modern pipeline runs entirely in Rust on the nightly pinned in
[rust-toolchain.toml](rust-toolchain.toml), without Java, Gradle or a separate
database server. The Java implementation and 2022 compiler reference were
retired after parity checks for the intended subset; both remain in Git
history. The historical evaluation corpus is separate from the active
workspace and from the release runs below.

| Component | Role |
| --- | --- |
| [Core](crates/core/README.md) | Typed test programs, control-flow analysis and coverage and fitness models |
| [Compiler driver](compiler/driver/README.md) | Compiler-backed API discovery, MIR analysis and instrumentation |
| [Engine](crates/engine/README.md) | Test generation, search, Cargo execution, archives and patch export |

The engine supports selected standalone libraries and Cargo workspace members,
including explicit feature selection and cached or workspace-local
dependencies. Its input model covers scalars, supported structs and fieldless
enums, string-based parsers, and bounded method sequences with scoped borrows
and checked generic instantiations. Unsupported APIs are reported rather than
silently treated as covered.

Seeded random search is the baseline. Mutation, crossover, seeding and
feedback-guided modes including bounded DynaMOSA are also available. The
instrumented runs provide coverage per selected function and available branch
fitness. Exported suites are verified again without instrumentation, and
generation leaves the original source and lockfile unchanged.

## Next milestones

### Broader library support

The next stage is to support more real library APIs, one callable family at
a time. The main gaps are direct trait methods, wider generic signatures,
return-value chains, and more complex ownership or lifetime relationships.
Binary targets and primary build scripts are separate extensions to Cargo
support. A useful milestone is an additional API that yields an importable,
replayable test, not just another signature that can be analyzed.

### More useful stateful tests

The [Gamie board plan](experiments/gamie-board-sequences.json) now generates
short read/write sequences on one mutable game. The seed varies the positions
and read order; the plan supplies the expected occupancy. A
[two-move plan](experiments/gamie-turn-cycle.json) varies ordered pairs of
fields, captures each active player before the move, and checks that both
fields retain the right players and the turn returns to the first player.
Longer sequences covering completed games and richer return-value chains are
the next opportunity. Explicit properties and supplied expectations remain
distinct from coverage-only tests.

### Easier adoption of generated suites

The current import preview maps archived modules to source files, and patch
export produces a reviewable diff without changing the destination. The
Quick-XML reference run confirms the full path from generation to application
and replay in a fresh copy. A Gamie run confirms the same workflow for a
selected Cargo workspace member with the `tictactoe` feature enabled. The
next stage is to verify more package layouts and feature combinations and make
conflicts and replay settings easier to understand.

## Reference runs

The [release runner](experiments/real-crates.sh) uses fixed releases, seed 42
and DynaMOSA. It reports coverage over selected function bodies, not over
entire libraries. The latest reference runs also verify patch import
and replay in fresh copies of standalone Quick-XML and the Gamie workspace.

| Release | Candidates | Block coverage | Archive replay | Behavior checked |
| --- | ---: | ---: | ---: | --- |
| Quick-XML 0.42.0 | 48 | 47/55 | 7 passed | [Exact decoded text, invalid input and two XML round trips](experiments/quick-xml-expectations.json) |
| Time 0.3.55 | 48 | 41/56 | 30 passed | [February lengths and month and weekday transitions](experiments/time-enum-method-checks.json) |
| Humantime 2.4.0 | 96 | 171/179 | 28 passed | [Parser coverage only](experiments/humantime-corpus.json) in this run; [explicit parser expectations](experiments/humantime-expectations.json) were verified separately |
| Gamie 0.14.0, Tic-Tac-Toe | 2 | 16/19 | 2 passed | [A legal first move and rejection of a repeated move on the same square](experiments/gamie-repeated-move-checks.json) |
| Gamie 0.14.0, workspace member with Tic-Tac-Toe | 9 | 18/22 | 9 passed | [Generated position and read-order variations with explicit occupancy checks](experiments/gamie-board-sequences.json) |
| Gamie 0.14.0, two moves with Tic-Tac-Toe | 9 | 19/23 | 9 passed | [Player identity on both fields and a return to the first player's turn](experiments/gamie-turn-cycle.json) |

The two-move archive also passes after patch import into a fresh Gamie
workspace. The same run rejects a deliberately wrong turn expectation
without producing a verified archive.

The [enum sampling comparison](experiments/compare-enum-sampling.sh) illustrates
why the reports retain the seed, budget and selected functions. For Time at
seed 42 and 96 candidates, trying distinct variants first covered 52/56
blocks versus 43/56 with random selection. The four remaining blocks are
compiler-generated fallback paths that cannot be reached by valid enum
values; they remain in the raw denominator so the runs are comparable.

### Reproducing the four release runs

With the four releases unpacked, their original lockfiles and Cargo
dependencies cached, the offline reference run is available through:

```sh
CARGO_NET_OFFLINE=true make real-crates CRATES_DIR=/path/to/unpacked-releases
```

The [manual CI workflow](.github/workflows/real-crates.yml) prepares the same
releases and publishes the replay report. Coverage is a comparison metric,
not a pass/fail threshold.

## Deferred: experiment storage

The native runtime writes traces locally, and routine test generation does
not need a database server. How to store larger experiment collections
remains open. Versioned result files and an embedded database such as
SQLite are both options; the choice depends on concurrent writes, recovery
after interrupted runs, querying and export. Short-lived execution traces
and persistent experiment results serve different purposes and can remain
separate.

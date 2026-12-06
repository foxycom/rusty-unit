# Native Rust engine — initial random-search milestone

Build all active components from the repository root with `make build`, or build
the CLI and its companion driver with `make engine`. No Java, Gradle, Redis or
PostgreSQL is needed. The root nightly selector applies to every active package
and supplies the `rustfmt` used for test export.

```sh
make search-example
```

Each example run gets a new directory and prints the path to its `summary.json`.
To run explicitly:

```sh
compiler/driver/target/debug/rusty-unit search \
  --crate /absolute/path/to/library \
  --output /existing/parent/new-run-directory \
  --seed 42 --samples 64 --timeout-seconds 120
```

The driver defaults to the `rusty-unit-driver` binary next to the CLI. Override it
with `--driver PATH` when necessary. Output must be a new directory outside the
source crate; neither existing runs nor original source files are overwritten.

## Scope

The engine targets one Cargo library at a time. Point `--crate` at the package
directory or the workspace root; when there are multiple members, pass
`--package NAME` with the selected package's Cargo name. For example:

```sh
compiler/driver/target/debug/rusty-unit search \
  --crate /absolute/path/to/workspace --package my-library \
  --output /existing/parent/new-run-directory
```

The engine resolves and locks the copied workspace as Cargo normally would,
but analyzes, instruments and replays only the selected library. Local path
dependencies must be inside the copied workspace. Archived module paths are
relative to the workspace root, for example `generated-tests/my-library/src/lib.rs`.

The engine uses the package's default Cargo features unless you pass
`--no-default-features`.
Use `--features feature_a,feature_b` to enable features explicitly. Resolution,
analysis, instrumented execution and replay all use the same feature flags;
the resolved features are recorded in `dependencies.stdout` when you override
defaults or specify features. The engine accepts registry dependencies already
in the local Cargo cache. Prepare dependencies with `cargo fetch --locked` from
the source package when it ships a lockfile; otherwise use `cargo fetch`.
RustyUnit itself runs Cargo offline. It reuses the copied lockfile without
updating it, or resolves one offline in the copy if none exists. Registry
dependencies are built normally; only the selected library is instrumented.

Git dependencies, paths outside the supplied root, primary build scripts,
binary-only and proc-macro targets, symlinks and special files are not yet
supported. It generates calls to
crate-root free functions with `i32` or supported named struct arguments. Structs
must be non-generic, crate-root declarations with public i32/bool fields in the
library source file. Each is freshly constructed and passed once by value.
Other parameter types and statically detected nonterminating regions are skipped.
The parser mode additionally handles public free functions with exactly one
shared `&str` argument, including callable paths in modules. The result is
discarded unless a configured check asserts the variant of a standard
`Result` or the exact value of a standard `Duration` or `Cow<str>` success payload.
Free functions accessible from the crate root can also take one `i32` and
one local, non-generic enum with 1–32 unit variants, in either order. The
driver checks the definition paths and variant forms. The engine selects
variant names by zero-based declaration index, not by discriminant, and
discards the function's return value. Public inherent methods on the same
enums are supported only as `fn(self, i32) -> u8` or `fn(self) -> Self`. The receiver is
passed by value; borrowed receivers, trait methods, data-carrying enums and
cross-crate enums remain outside the slice.

By default, each target with an enum input tries every distinct variant before
sampling repeats or applying search operators to that target. Explicit checks
retain their supplied inputs and order, and count toward the first pass.
The same candidate budget applies, so a small budget may cover only a prefix.
Use `--enum-sampling random` to reproduce the previous sampling policy.
The HIR/MIR artifacts and skipped candidate functions are retained for inspection.
The engine also generates one bounded inherent-method sequence per eligible
struct, with scoped borrows if a supported method takes references. For simple
generic free functions it samples the driver-selected concrete scalar signature.
It can also construct eligible concrete named structs for by-value consumers.
Escaping references, nested structs, and unrestricted statement-sequence
generation remain future milestones.

Sampling uses the documented SplitMix64 algorithm with the supplied 64-bit seed.
Functions are selected round-robin in sorted-name order. Each argument is sampled
from either full-range `i32` values or the pool MIN/-1/0/1/MAX.
Struct bool fields are sampled as 0/1 seed slots and emitted as bool literals.
This is the default `--algorithm random-search` baseline, not a
coverage-guided evolutionary algorithm.
`--samples` is a hard candidate budget (1..10000); the process timeout (1..3600
seconds) applies separately to each Cargo stage. On macOS/Linux, timeouts terminate
the entire stage process group, including test executables. This executes real
crate code and is not a security sandbox. Windows execution is not supported yet.

### String parser inputs

String targets use a bounded, seed-rotated corpus of date and duration strings,
empty input, malformed text, and escaped or Unicode characters. Every search
mode uses this corpus for string targets; numeric seeding, mutation, and
crossover do not generate string offspring. The tests exercise valid and
invalid inputs without asserting a particular result. Exact string values are
saved in `test-cases.json` IR v8 and `summary.json`'s optional `string_argument`.

Use `--parser-corpus PATH` to replace the corpus for individual functions. The
file is a JSON object from crate-relative parser paths to non-empty arrays of
strings, for example `{"duration::parse_duration":["1s","-1s",""]}`.
Paths not eligible for string generation are rejected. Unlisted eligible
functions still use the built-in corpus. The input file is saved as
`parser-corpus.json` in the run directory as the effective ordered corpus.

An entry can instead be an explicit check, for example
`{"input":"1s","expect":"ok"}` or `{"input":"bad","expect":"err"}`.
Variant checks require a compiler-verified standard `Result`. For
`Result<Duration, _>`, a check can also assert the exact success payload:

```json
{"input":"1.5s","expect":{"duration":{"seconds":1,"nanoseconds":500000000}}}
```

Specify normalized values: `seconds` is an unsigned 64-bit integer and
`nanoseconds` must be between zero and 999999999. Both values come from the
corpus, not from observed output. Checks run once before ordinary inputs for that target, must
fit in the requested sample budget, and are included in the exported archive
even when they add no coverage. If a checked case panics or the expected
result does not match, the run fails and retains diagnostics instead of
publishing a successful archive. A checked-only list falls back to the
built-in corpus after its required checks. Variant-only checks use IR v9;
exact duration checks use IR v10.

For `Result<Cow<'_, str>, _>`, use `{"input":"a &amp; b","expect":{"text":"a & b"}}`
to check the entire success payload (IR v13). This works with both borrowed
and owned text and fails on `Err` as well as on unexpected text. Byte slices,
other success types and custom lookalikes are not accepted as text targets.

For an explicit string round trip, use an encoder path as a corpus key:

```json
{
  "escape::escape": [
    { "input": "a < b & é", "expect": { "round_trip": "escape::unescape" } }
  ]
}
```

IR v14 supports a narrow encoder signature: a public safe function taking
`impl Into<Cow<'a, str>>` and returning that standard `Cow<'a, str>`. The
driver checks the bounds for an inferred string-literal input; the engine
selects these generic encoders only when named in the corpus. The decoder
must be a selected `&str -> Result<Cow<'_, str>, _>` target. The generated
test checks that the decoded text equals the original input. The property is
user-supplied; the engine does not infer that arbitrary functions are inverses.

### Exact enum-method checks

Pass `--enum-method-checks PATH` to pin a named receiver variant and any integer
argument to an explicit return value. Keys are crate-relative method
paths matched against the compiler's catalog, not arbitrary Rust expressions:

```json
{
  "month::Month::length": [
    { "variant": "February", "argument": 2023, "expect": 28 },
    { "variant": "February", "argument": 2024, "expect": 29 }
  ],
  "month::Month::next": [
    { "variant": "December", "expect": "January" }
  ]
}
```

Each check spends one visit to its target before that target's ordinary samples.
Unknown targets or variants and budgets that cannot fit all checks are rejected
before execution. Checked cases contribute coverage but are never used as
mutation or crossover parents. Every passing check is archived, even if it
adds no coverage. A mismatch fails the run and retains its evaluation logs.
For `fn(self) -> Self`, omit `argument` and name the expected variant of the
same enum. Variant matching does not require the enum to implement `PartialEq`
or `Debug`.
IR v12 records exact `u8` assertions; IR v13 records exact variant assertions.
These checks do not infer expectations or enable general return-value chains.

### Repeated-move checks

`--repeated-move-checks PATH` runs an explicit, standalone scenario corpus
instead of the automatic targets. Set `--samples` to the number of corpus
cases. Each case constructs a fresh game, places a piece at the supplied
zero-based row and column (0–2), then asserts that repeating the same move on
the same receiver returns the named error variant. The first call must succeed.

IR v15 supports a public no-argument `Result<Self, E>` constructor with an
uninhabited error, and a public inherent `(&mut self, usize, usize) -> Result<(), E>`
method of the same type with a local fieldless enum error. The compiler checks
the types and public paths, including direct public re-exports from hidden
child modules. Coordinates and expectations come from the corpus, not MIR;
this is not general synthesis of stateful traces or input preconditions.

### Generated board sequences

`--board-sequences PATH` selects compiler-checked constructor, write and
read methods on one owner; it is separate from the repeated-move and parser
corpora. The read is a public inherent method with `(&self, usize, usize)`
arguments and a standard `Option` of a local fieldless enum as its result.

The [Gamie plan](../../experiments/gamie-board-sequences.json) supplies the
expected occupancy for an untouched and a played field. RustyUnit varies
the field and read order using the seed. A sequence reads a field before
and after a successful move and can also check an untouched neighbor,
using the same game object throughout. The first nine candidates use
different positions. Up to 27 candidates cover the three orders for every
position on a 3×3 board. Pass a matching `--samples` budget (1–27).

IR v16 records each ordered write and read, the coordinates and the supplied
occupancy expectations. These checks are never inferred from observed return
values. They are retained for uninstrumented replay even if two sequences
cover the same blocks. A failed board check prevents a verified archive.

The [two-move plan](../../experiments/gamie-turn-cycle.json) also names a
`next_player` method and supplies explicit turn-cycle expectations. The
driver checks that it returns the same fieldless enum that the read method
returns inside `Option`. IR v17 binds the player before each move and checks
that both fields retain their respective players. It also checks the configured
player alternation and whose turn follows the second move. These comparisons
use enum variant identity and do not require `Copy`, `Debug`, or
`PartialEq`. The two-move budget is 1–72 distinct ordered pairs of cells.

### Constant seeding

`--algorithm constant-seeding` requests MIR schema 2 to read resolved `i32`
constants from supported branch comparisons. Each target uses only the constants
from its own body or selected method sequence. Every other visit tries one
constant in one `i32` input slot, rotating through the slots. Exact constants
come first in sorted order, then their distinct, representable neighbors
(`value - 1` and `value + 1`). The remaining inputs use the same RNG draws as
random search. Targets without usable constants or `i32` slots, exhausted pools,
and older drivers emitting MIR schema 1 use ordinary random sampling.

The mode does not infer a comparison's corresponding parameter, solve constraints,
or use execution feedback to select inputs. Seeded candidates consume the same
budget as random candidates and use the same validation, execution, and archive
replay. Test-case IR and summary schemas are unchanged. Run `make seeding-example`
to compare both modes on a rare equality branch with the same seed and budget.

### Callable seeding

`--algorithm callable-seeding` alternates between baseline sampling and calling a
public static factory before a supported free-function target. It replaces only
the first eligible by-value struct argument. The factory must take only
`i32`/`bool` inputs (or none) and return exactly the required struct type,
including any concrete type argument. Factories are chosen in sorted path order
from the driver's existing inherent-call catalog. Without a match, the engine
uses the original field-literal construction; it does not recurse into factory
arguments, add support for private fields, or change existing method plans.

Seeded candidates record the actual factory-to-consumer call order and their
scalar slots in that program, with factory inputs replacing the original field
slots. Both calls must appear in real execution feedback, but factory-only
blocks are not added to the baseline coverage objectives. These programs reuse
the existing associated-call IR (version 3, or 7 for concrete generic owners).
Use `make callable-seeding-example` for an equal-budget comparison against
random search and constant seeding.

### Validated crossover

`--algorithm crossover` starts each target with the same two candidates as
`constant-seeding`. Each later visit tries one splice: keep a prefix of the
most recent candidate and append a suffix from the preceding candidate for the
same target. A prefix must retain the primary call. The fragments cannot split
scopes or use definitions from discarded statements, and donor value IDs are
remapped before type and ownership validation. No cross-parent value rebinding
is attempted. Whole fragments are allowed when short tests lack internal cuts.

A rejected or oversized splice (over 256 statements) uses the constant-seeding
candidate for that slot, without retrying the splice. Successful
children record `parent_id` and the optional `donor_id` in the summary, along
with actual call order and literal slots. This is additive metadata; no IR
schema changes are required. The batch still uses no execution feedback to
choose parents. `make crossover-example` compares the two algorithms with
identical seeds and candidate budgets.

### Fixed-target selection

`--algorithm fixed-target-selection` evaluates a constant-seeded starting
population and then generates batches of scalar mutants from evaluated parents.
Batch size is the greater of eight candidates and two visits per callable,
capped by the remaining candidate budget. Parents are kept separately for each
primary callable. The preference front selects the best measured individual
for each still-uncovered goal of that callable; the rest are ordered into
Pareto fronts over those same goals. Goals come from the original MIR analysis
and include Boolean outcomes and supported explicit integer `match` arms. No
dependencies are used to activate new goals. An arm is removed from ranking
after a passing test reports zero distance to it. Fitness compares the
approach level then branch distance; a missing value ranks after a measured
one, never as a numeric zero. Within equal rank, shorter programs and then
smaller candidate IDs come first.

Each generation retains up to four passing parents per callable and rotates
through them on the next visit. An unavailable or unmutable parent falls back
to the constant-seeding candidate at that position, without consuming an extra
slot. All instrumented generations share one `--timeout-seconds` budget;
analysis stages and uninstrumented archive replay retain their existing
per-stage limits. An unsuccessful generation stops the run, without retrying.
Use `make selection-example` for the equal-budget comparison.

This mode keeps the existing greedy block-coverage archive, not the DynaMOSA
archive. Each `generations/<n>/` contains its typed programs, logs, traces and
evaluation, plus `selection.json` schema 1 with per-callable fronts and ordered
parent IDs after a successful batch. A successful run also writes the ordinary
root `summary.json`, `test-cases.json`, and the aggregated `evaluations.json`.

### Bounded DynaMOSA

`--algorithm dynamosa` reuses the batched engine, constant seeds, scalar
offspring and budgets from fixed-target selection. Initially only independent,
reachable Boolean outcomes and supported explicit integer arms are active.
An uncovered goal is activated after its prerequisite Boolean outcome or arm
is measured as covered. A chain can mix both kinds of goal. Missing labels,
multiple prerequisites, cycles, or unsupported controller edges (including
default and shared switch targets) exclude the dependent chain. When a passing
test reaches a goal before it was active, its measured coverage is still credited.

Parent selection ranks only active goals using the preference and Pareto
fronts. Within each front, subvector dominance ranks candidates by the largest
number of active objectives on which any peer scores better (lower is better).
Length and candidate ID break ties. Selection still excludes failed tests and
does not retry a failed batch or exceed the requested sample budget.

For each covered goal the archive retains the shortest passing test, breaking
ties by earliest candidate ID. The exported suite includes the deduplicated
representatives and, if needed, additional passing cases that preserve observed
normal-flow block coverage. Like the other modes, the suite must pass replay
without instrumentation. `branch-archive.json` records each supported goal,
its prerequisite and representative, plus remaining active/unsupported goals.
Each generation's `selection.json` records active goals before and after
evaluation. DynaMOSA uses schema 2 for both files when analyzed arm goals are
present: a Boolean goal carries `outcome`, and an arm goal carries `target_block`.
Boolean-only runs retain schema 1. Use `make dynamosa-example` for the
equal-budget comparison.

This is a bounded native mode, not full Java parity: it uses the existing
per-callable scalar offspring policy and does not extrapolate fitness through
integer prerequisites. Arm fitness remains direct; unsupported control-dependence
graphs remain outside dynamic activation.

## Run directory

- `hir.json`, `mir.json`: fresh analysis of the unmodified copy. The opt-in
  seeding run's MIR can include per-callable `comparison_constants`.
- `associated.json`: separate versioned catalog of supported inherent calls.
  An older driver that does not write this file can still run the free-function baseline.
- `generic.json`: separate versioned catalog of compiler-approved generic
  instantiations, concrete generic struct definitions and their consumers.
  Missing output from an older driver is treated as no generic targets.
- `enum-method-checks.json`: exact user-supplied enum-method checks when opted in.
- `repeated-move-checks.json`: verified constructor, method, and checked positions
  for the standalone repeated-move corpus.
- `board-sequences.json`: selected board methods and the supplied occupancy
  expectations. The generated order and positions are in `test-cases.json`.
- `skipped.json` (schema 1): sorted, deduplicated diagnostics from the driver
  and engine. Each item records a scope (`api`, `instantiation`, or
  `method_sequence`), stage, kind, path, and human-readable reason.
  `driver_report_available` is false when an older driver did not export its
  diagnostics; an empty report then does not imply full driver coverage. The
  report also exists when analysis succeeds but leaves no runnable targets.
  This is a report of observed exclusions, not an inventory of every public
  export or a measure of API coverage. The legacy `summary.json` field
  `skipped` remains unchanged.
- `traces.txt`: actual execution feedback for generated test IDs.
- `evaluations.json`: versioned results from the instrumented batch, keyed by
  the same candidate IDs as `test-cases.json`.
- `summary.json`: seed, exact candidates, exported archive, pass/panic counts,
  covered/total normal-flow blocks and skipped functions. No fabricated coverage.
- `coverage-by-function.json` (schema 1): enum sampling policy and measured
  covered/total normal-flow blocks for each selected MIR body, including bodies
  with zero coverage. The counts come from the instrumented cases retained in
  the archive; this report is written only after uninstrumented replay passes.
- `test-cases.json`: versioned typed programs derived from those candidates
  and the analyzed signature catalog. The engine validates and renders this IR
  for both instrumented candidates and archived tests; raw source snippets are
  not accepted as test statements. The container records the struct catalog;
  individual scalar programs remain IR v1, struct programs use IR v2, and
  associated programs use IR v3 with a separate method signature catalog;
  programs that use borrow bindings and scopes use IR v4; explicit generic calls
  use IR v5 and the typed generic catalog; generic struct construction uses
  IR v6, associated calls on generic owners use IR v7, and string literals use
  IR v8. Explicit parser variant and duration checks use IR v9 and v10;
  fieldless enum variants use IR v11, checkable `u8` methods use IR v12,
  exact text and enum transitions use IR v13, and explicit text round trips
  and literal-backed Cow encoders use IR v14. Repeated-move checks use IR v15.
- `crate/`: the runnable library copy containing only archived passing tests at the
  end of a successful run. The archive is verified again without instrumentation.
  The temporary monitor module and its two runtime files are removed from this
  final copy, leaving ordinary Rust tests without runtime-helper calls.
- `generated-tests/`: standalone formatted test modules. Each relative path
  identifies the original source file to which that module was appended in
  `crate/` (for example, `generated-tests/src/lib.rs`). Only the generated text
  is formatted, using the target's Rust edition.
- `archive-import.json` (schema 1): written after uninstrumented verification.
  It records the toolchain, selected package and workspace-relative manifest,
  feature options, and each archived module's workspace-relative destination.
  The IDs in `behavior_checks` have explicit corpus expectations; those in
  `coverage_only` exercise code without asserting a result.
- Stage `.stdout`/`.stderr` logs and separate Cargo target directories. Failed or
  timed-out runs are retained with logs instead of being mistaken for success.

### Importing a verified archive

Preview the file mappings without writing or starting Cargo:

```sh
rusty-unit import-preview --archive /path/to/run --crate /path/to/workspace
```

The JSON output lists each generated module and destination, counts behavior
checks and coverage cases, flags an existing `rusty_tests` module, and gives
the replay command as an argument list. Missing files and paths resolving
outside the archive or destination workspace are rejected. The preview does
not verify that a destination workspace is at the original revision.

To review and check the exact changes instead of appending the modules by
hand, export a unified diff and test it from the workspace root:

```sh
rusty-unit import-patch --archive /path/to/run --crate . > rusty-unit.patch
git apply --check rusty-unit.patch
```

The export is read-only and refuses destinations with an existing
`rusty_tests` module. Apply a reviewed patch with `git apply rusty-unit.patch`;
it appends the unit tests to the original source files, preserving the
module's visibility context. The engine never edits the input workspace.

From the original workspace root, use the toolchain, package and feature options
recorded in the manifest to replay with no compiler wrapper:

```sh
cargo +<toolchain> test --offline --locked --package <package> --lib -- rusty_tests::case_
```

Add `--no-default-features` or `--features <list>` before `--` as recorded.
If the original did not ship a lockfile, use the resolved lockfile from
`crate/Cargo.lock` in the workspace where you replay to match the verified run.

### Per-candidate evaluation

`evaluations.json` schema 1 lists the fixed branch goals and a result for each
scheduled candidate. A branch goal is identified by its MIR `function_id`,
`source_block`, and Boolean `outcome`. Each passing candidate in a validated
batch records covered normal-flow blocks as `[function_id, block]` pairs and any
measurable branch fitness: approach level, raw distance, precision, and
normalized score. An absent goal measurement means unknown, not zero. Failed
tests do not contribute coverage or fitness. Generic coverage and fitness are
credited only when the program directly calls the catalog-selected target.

The additive `match_arm_goals` list identifies reachable, exported integer arm
goals by `function_id`, `source_block`, and `target_block`. Each candidate's
`match_arm_fitness` lists only directly observed goals with the same fitness
fields as Boolean branches: approach level zero, the minimum measured distance
across switch executions, precise feedback, and normalized score. Zero distance
means the arm was taken; a missing entry means its distance is unknown. These
fields guide fixed-target parent selection and DynaMOSA ranking, activation and
branch representatives.

The report also records instrumented-batch failures: compilation failure,
timeout, execution error, or incomplete feedback. A case known to have started
but not finished before a timeout is marked `timed_out`; cases without a
confirmed result remain `unknown`, or `not_run` after a compiler rejection.
An unsuccessful batch publishes no coverage or fitness and is not archived.
Compiler diagnostic records appear in `execution.stdout`; see
`execution.stderr` for Cargo and monitor messages. The report's `complete`
status describes the instrumented batch, not the later archive replay.
Fixed-target selection and DynaMOSA use both kinds of feedback. The other modes
retain their original single-batch policies.

Except for DynaMOSA's per-goal representatives, the archive retains a passing
test only if it adds a normal-flow block objective.
Tests that panic are reported but not archived or counted as passing-test coverage.
Generated tests exercise executions; they do not infer correctness assertions or
automatically assert that observed behavior is the intended behavior. The result
format is a local first implementation, not a decision about final experiment
storage. PostgreSQL/Redis replacement is still a separate roadmap decision.

## Struct milestone and format changes

`make struct-example` generates and archives tests that construct a non-Copy Point
from an i32 and a bool, pass it to a free function, and collect actual coverage.
Private/non-scalar fields and unsupported type/module paths are explicitly skipped.
The validator rejects incorrect/duplicate/missing fields, unknown struct types,
and use after move (including passing the same struct twice in one call).
All structs are conservatively non-Copy until trait facts are exported.

`summary.json` schema 2 uses flattened scalar seed slots in `Candidate.arguments`:
slots, in parameter order and then struct-field declaration order. Bool slots are
0/1. Consult `test-cases.json` for the typed program and catalog rather than
interpreting these slots as a function's flat Rust argument list. HIR and MIR
formats are unchanged. Existing i32-only candidates retain their sampling order
when no method sequences are available.

## Inherent method milestone

`make method-example` exercises `Point::new → read → update → read → finish`.
The engine selects the first eligible path in sorted order for each role: a
static initializer returning the owner, a zero-argument scalar reader taking
`&self`, a unit-returning mutator taking `&mut self`, and optionally a
zero-argument method consuming `self`. All selected bodies must have available
MIR control-flow analysis. This policy selects by signature, not method name
or inferred behavior. The scalar-only method sequence has no borrow bindings
or reference returns.

Runs that generate an associated sequence use schema 3 for both `summary.json`
and `test-cases.json` when no candidate uses a borrow binding. Associated
candidates record `call_sequence` in call order; their scalar seed slots also
follow call order. The IR container records
the typed `methods` catalog. Runs without method or generic candidates retain
the schema 2 output. The same validated program is rendered for the instrumented run and
the uninstrumented archive. Fixture assertions verify the method example's
state change; the generator does not invent assertions.

## Scoped borrow milestone

`make borrow-example` constructs two instances, uses a shared argument and
its nested reborrow for the first two comparisons, releases the shared loan,
and mutates through a reborrow of a mutable argument. The final shared call
observes the updates before the receiver is consumed. The plan prefers a
reader with one `&Self` argument and a mutator with one `&Self` or
`&mut Self` argument, falling back to the scalar-only role when needed. It
selects by signature, not by name; borrow scopes cannot cross tests, and
reference returns are not generated.

Runs that generate a scoped loan use schema 4 for the summary and IR container.
Only scalar inputs are sampled; borrow bindings are derived from already
constructed values and saved in the typed program.

## Generic free-function milestone

`make generic-example` generates `measure::<i32>`; the fixture's `Measure`
trait is not implemented for `bool`. The chosen type is stored with the
candidate and in the validated IR. Runs that generate generic calls use schema
5 for the summary and IR container. The archive reruns the same explicitly
instantiated calls without the monitor.

Coverage objectives refer to the generic definition's MIR. The engine credits
its blocks only to tests that directly select that generic target, not to
other generated tests that happen to enter the body indirectly. The raw trace
does not identify monomorphizations, including any calls within that target.

## Generic named-struct milestone

`make generic-struct-example` constructs `Packet<i32>` and `Packet<bool>`
from their compiler-resolved scalar fields, passes each instance by value
to a matching monomorphic free function, and reruns the archive without
instrumentation. The type argument is saved in each generic construction
statement, and the struct field catalog uses its concrete key (e.g.
`Packet::<i32>`). Samples follow parameter order, then field declaration order.

Runs that generate a generic construction use schema 6 for the summary and IR
container. They do not add a generic function type argument to the consumer:
`consume_i32` itself is not generic. When no such candidates are generated,
older schemas omit these extra structs and signatures.

## Generic inherent-method milestone

`make generic-method-example` generates `Packet::<i32>::new → read → update
→ read → finish`. The driver resolves the example's `Measure::Reading` to
`i32`, and the fixture checks that the post-update read observes a change.
Runs that generate these calls use schema 7 for the summary and typed IR.
The same validated program reruns without the monitor in the archive.

The raw trace labels each generic MIR body by the chosen method path, including
if user code indirectly calls it with another type. Coverage for that body is
credited only to a generated test that explicitly selects the method. The
trace does not distinguish monomorphizations within such a test.

## Scalar mutation

`--algorithm scalar-mutation` uses the same round-robin target schedule and
same initial random program per target as the default. On later visits it
clones the previous program for that target and changes exactly one typed
literal: `bool` flips, and `i32` takes a seeded step of ±1 (stepping inward at
the range limits). A target without literals repeats unchanged and still
consumes one slot. Every program is validated before execution and before it
can become a parent. Mutants include `parent_id` in the summary, and their
scalar arguments, typed IR, and archived Rust reflect the same change.

The batch is generated before execution. Panics do not contribute coverage,
there are no retries or feedback-based parents, and there is no new IR version.
An incomplete or timed-out run fails and keeps its stage logs rather than
publishing coverage as if the batch finished.

## Structural mutation

`--algorithm structural-mutation` starts with the same seed programs. Each
later candidate proposes inserting a self-contained copy of the target's
original seed fragment with fresh value IDs, or deleting a statement and all
transitive users of its result. Scope markers are not removed independently.
An edit must preserve the primary target call and pass the same type, move
and scope validation as any other program. At most one proposal of each kind
is tried per slot; if neither is valid the parent is repeated. Insertions
cannot grow a program beyond 256 statements. The summary records the edited
literal slots and, for method targets, the actual call sequence.

`make mutation-example` compares the three modes on the toy crate with seed
42 and 64 candidates each. Random search covered **7/7** normal-flow blocks
(four archived tests); scalar and structural mutation each covered **4/7**
(two archived tests each). All three runs had 64 passes, zero panics and no
incomplete feedback. This fixture is a regression check, not a measure of
general search quality. Like scalar mutation, structural mutation is a
pre-generated batch, not a feedback-guided search.

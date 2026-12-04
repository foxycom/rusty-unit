# RustyUnit modernization

Work in small, independently verifiable milestones. Preserve the 2022 compiler
implementation as a reference; the active Rust project is `compiler/driver`.

## Compiler pipeline

- [x] Pinned modern compiler driver, argument/sysroot handling, and smoke tests.
- [x] Opt-in HIR export for a limited subset, retaining the Java JSON contract.
- [x] Human-readable HIR report from the same internal model.
- [x] Read-only MIR export with basic blocks, terminators, and typed CFG edges.
- [x] Control-dependence analysis with explicit exit/unwind/nontermination policy.
- [x] Opt-in normal-flow block instrumentation and execution-feedback smoke test.
- [x] First i32 comparison distances and fitness for unambiguous acyclic CDG prerequisite chains.
- [ ] Extend distance provenance across MIR blocks and support additional numeric types/match targets.
- [ ] Reconnect the original Java generator and run a minimal search end-to-end.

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

# Historical reference implementations — not active code

Nothing in this directory belongs to the active Cargo workspace or modern build.
The unused standalone source writer was removed; it remains recoverable from Git.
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

# RustyUnit core

Compiler-independent building blocks shared by the compiler driver and the
native Rust engine:

- HIR/MIR interchange models and human-readable HIR reports.
- Control-dependence graph analysis.
- Exact i32 branch-distance arithmetic.
- Trace parsing and conservative branch-goal fitness.
- Validated typed test-case IR, signatures, value IDs and Rust rendering.

This crate has no `rustc_private`, compiler libraries, build script, Java, or
database dependencies. Its only direct dependency is Serde. It is tested with the
same dated nightly as the driver; a second Rust toolchain is not required.

From the repository root:

```sh
cargo test --locked -p rusty-unit-core
```

`src/distance.rs` is std-only. The instrumentation smoke tests copy it beside the
standalone monitor under the name `branch_distance.rs`, so runtime and host use
the same arithmetic implementation without a runtime Cargo dependency.

The initial test-case IR accepts i32/bool literals and typed function calls with
optional scalar result bindings. It rejects undefined/redefined values, wrong
argument types/counts, unknown/invalid paths and unsupported result bindings
before rendering Rust. IR v2 adds named struct construction and conservative
non-Copy move tracking: fields are type-checked and consumed struct values cannot
be reused. IR v3 adds associated calls with explicit receiver IDs and a catalog
distinguishing static, owned, shared and mutable calls. A shared or mutable
receiver is borrowed only for the call; an owned receiver is consumed. IR v4
adds explicit scopes, borrow bindings, and shared/mutable reference arguments.
A borrow identifies its source, either an owned struct or a live reference for
a reborrow. The validator conservatively keeps loans live until the declaring
scope ends, checks for conflicting aliases and moves, and prevents bindings
from escaping their scope. It does not implement Rust's more permissive
last-use analysis. IR v5 adds free-function calls with an explicit scalar type
argument. The validator uses the compiler catalog's concrete signature and
rejects unapproved arguments before rendering Rust. IR v6 adds named generic
struct construction with a typed scalar argument and field types checked
against the exact instantiation. `Packet<i32>` and `Packet<bool>` are distinct
owned values; both are conservatively moved on by-value use. IR v7 records
the concrete owner and method name on generic associated calls. Receiver
validation uses that exact owned type, while return types are already
resolved by the driver. IR v1–v6 programs still validate and render as before.
Reference returns and reference fields are not represented. Unknown free-function return types can only be
discarded, never bound as a scalar.

IR v8 adds an escaped string-literal statement of type `&str` and allows passing
it to a compiler-cataloged function. Parser calls use discard-only results.
IR v1–v7 remain valid for their original statement types.

IR v9 adds explicit `Ok`/`Err` checks for compiler-verified `Result` returns.
IR v10 additionally asserts exact normalized seconds and nanoseconds for
compiler-verified `Result<Duration, _>` returns. It does not expose the error
payload or infer an expected value from the implementation.

This does not change the existing HIR/MIR contracts or experiment storage.

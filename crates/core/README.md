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
receiver is borrowed only for the call; an owned receiver is consumed. IR v1
and v2 programs still validate and render as before. General references and
generics are not represented. Unknown free-function return types can only be
discarded, never bound under a fabricated scalar type.

This does not change the existing HIR/MIR contracts or experiment storage.

# RustyUnit core

Compiler-independent building blocks shared by the compiler driver and the
planned native Rust engine:

- HIR/MIR interchange models and human-readable HIR reports.
- Control-dependence graph analysis.
- Exact i32 branch-distance arithmetic.
- Trace parsing and conservative branch-goal fitness.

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

Extraction preserves the existing serialization contracts and behavior. It does
not implement a production test generator or change experiment storage.

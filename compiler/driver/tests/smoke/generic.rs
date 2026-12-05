use super::{ScratchCrate, driver, successful};
use rusty_unit_core::generic::{Catalog, GenericStructType, ScalarArgument};
use rusty_unit_core::mir_model::{Analysis, trace_id};
use rusty_unit_core::test_case::{Output, ValueType};
use std::fs;

#[test]
fn generic_catalog_proves_bounds_and_shares_definition_identity_with_mir() {
    let fixture = ScratchCrate::fixture("generic", &["src/lib.rs"]);
    let catalog_path = fixture.0.join("generic.json");
    let mir_path = fixture.0.join("mir.json");
    let hir_path = fixture.0.join("hir.json");
    let compile = || {
        let mut command = driver();
        command.current_dir(&fixture.0).args([
            "--crate-name=generic_fixture",
            "--crate-type=lib",
            "--edition=2024",
            "--emit=metadata",
            "src/lib.rs",
        ]);
        command
    };
    successful(compile().output().unwrap());
    assert!(!catalog_path.exists());
    let output = successful(
        compile()
            .env("RU_CRATE_NAME", "generic_fixture")
            .env("RU_GENERIC_OUTPUT", &catalog_path)
            .env("RU_MIR_OUTPUT", &mir_path)
            .env("RU_HIR_OUTPUT", &hir_path)
            .output()
            .unwrap(),
    );
    let diagnostics = String::from_utf8_lossy(&output.stderr);
    for (name, reason) in [
        ("measure::<bool>", "trait obligations not proven"),
        ("bool_only::<i32>", "trait obligations not proven"),
        ("unavailable", "no admissible scalar instantiation"),
        (
            "unconstrained::<bool>",
            "only one instantiation per MIR body",
        ),
        ("two", "exactly one explicit type parameter"),
        ("lifetime_bound", "only simple trait bounds"),
        ("projected", "only scalar or type-parameter"),
        ("Restricted::<bool>", "trait obligations not proven"),
        ("Hidden::<i32>", "not publicly constructible"),
        ("Nested::<i32>", "only scalar or type-parameter fields"),
        ("consume_wide", "unsupported type argument"),
    ] {
        assert!(
            diagnostics
                .lines()
                .any(|line| line.contains(name) && line.contains(reason)),
            "{diagnostics}"
        );
    }
    let catalog: Catalog = serde_json::from_slice(&fs::read(catalog_path).unwrap()).unwrap();
    assert_eq!(catalog.schema_version, 2);
    assert_eq!(catalog.name, "generic_fixture");
    assert_eq!(catalog.targets.len(), 3);
    let mir: Analysis = serde_json::from_slice(&fs::read(mir_path).unwrap()).unwrap();
    assert_eq!(mir.functions.len(), 7);
    for (target, (name, ty, value_type)) in catalog.targets.iter().zip([
        ("bool_only", ScalarArgument::Bool, ValueType::Bool),
        ("measure", ScalarArgument::I32, ValueType::I32),
        ("unconstrained", ScalarArgument::I32, ValueType::I32),
    ]) {
        assert_eq!(target.path, name);
        assert_eq!(target.instantiation.type_argument, ty);
        assert_eq!(
            target.instantiation.signature.parameters,
            [value_type.clone()]
        );
        assert_eq!(
            target.instantiation.signature.output,
            Output::Value(value_type)
        );
        let body = mir.functions.iter().find(|f| f.name == name).unwrap();
        assert_eq!(body.src_file_path, target.src_file_path);
        assert_eq!(body.trace_id, trace_id("generic_fixture", name));
    }
    let concrete = |path: &str, type_argument| GenericStructType {
        path: path.into(),
        type_argument,
    };
    assert_eq!(catalog.structs.len(), 3);
    for (definition, (ty, fields)) in catalog.structs.iter().zip([
        (
            concrete("Packet", ScalarArgument::I32),
            vec![("payload", ValueType::I32), ("enabled", ValueType::Bool)],
        ),
        (
            concrete("Packet", ScalarArgument::Bool),
            vec![("payload", ValueType::Bool), ("enabled", ValueType::Bool)],
        ),
        (
            concrete("Restricted", ScalarArgument::I32),
            vec![("payload", ValueType::I32)],
        ),
    ]) {
        assert_eq!(definition.ty, ty);
        assert_eq!(
            definition
                .definition
                .fields
                .iter()
                .map(|field| (field.name.as_str(), field.ty.clone()))
                .collect::<Vec<_>>(),
            fields
        );
    }
    assert_eq!(catalog.struct_consumers.len(), 3);
    for (consumer, (name, ty)) in catalog.struct_consumers.iter().zip([
        ("consume_bool", concrete("Packet", ScalarArgument::Bool)),
        ("consume_i32", concrete("Packet", ScalarArgument::I32)),
        (
            "consume_restricted",
            concrete("Restricted", ScalarArgument::I32),
        ),
    ]) {
        assert_eq!(consumer.path, name);
        assert_eq!(
            consumer.signature.parameters,
            [ValueType::GenericStruct(ty)]
        );
        let body = mir.functions.iter().find(|f| f.name == name).unwrap();
        assert_eq!(body.src_file_path, consumer.src_file_path);
        assert_eq!(body.trace_id, trace_id("generic_fixture", name));
    }
    let hir: serde_json::Value = serde_json::from_slice(&fs::read(hir_path).unwrap()).unwrap();
    let callables = hir["callables"].as_array().unwrap();
    assert_eq!(callables.len(), 1);
    assert_eq!(callables[0]["Function"]["name"], "ordinary");
}

use super::{ScratchCrate, driver, successful};
use rusty_unit_core::associated::{Catalog, ReceiverMode};
use rusty_unit_core::generic::{GenericStructType, ScalarArgument};
use rusty_unit_core::mir_model::{Analysis, trace_id};
use rusty_unit_core::test_case::{Output, ValueType};
use std::fs;

#[test]
fn concrete_impl_methods_are_proven_and_projections_are_resolved() {
    let fixture = ScratchCrate::fixture("generic-methods", &["src/lib.rs"]);
    let catalog_path = fixture.0.join("associated.json");
    let mir_path = fixture.0.join("mir.json");
    let output = successful(
        driver()
            .current_dir(&fixture.0)
            .args([
                "--crate-name=generic_methods_fixture",
                "--crate-type=lib",
                "--edition=2024",
                "--emit=metadata",
                "src/lib.rs",
            ])
            .env("RU_CRATE_NAME", "generic_methods_fixture")
            .env("RU_ASSOCIATED_OUTPUT", &catalog_path)
            .env("RU_MIR_OUTPUT", &mir_path)
            .output()
            .unwrap(),
    );
    let diagnostics = String::from_utf8_lossy(&output.stderr);
    for (name, reason) in [
        ("Packet::<bool>::new", "trait obligations not proven"),
        (
            "Packet::<i32>::has_extra_bound",
            "trait obligations not proven",
        ),
        ("Packet::<i32>::projected_array", "unsupported return type"),
        ("explicit_lifetime", "method-level generic parameters"),
    ] {
        assert!(
            diagnostics
                .lines()
                .any(|line| line.contains(name) && line.contains(reason)),
            "{diagnostics}"
        );
    }
    let catalog: Catalog = serde_json::from_slice(&fs::read(catalog_path).unwrap()).unwrap();
    let mir: Analysis = serde_json::from_slice(&fs::read(mir_path).unwrap()).unwrap();
    assert_eq!(catalog.schema_version, 3);
    assert_eq!(catalog.methods.len(), 3);
    assert_eq!(mir.functions.len(), 3);
    let owner = GenericStructType {
        path: "Packet".into(),
        type_argument: ScalarArgument::I32,
    };
    for (method, (name, receiver, parameters, output)) in catalog.methods.iter().zip([
        (
            "new",
            ReceiverMode::Static,
            vec![ValueType::I32],
            Output::Value(ValueType::GenericStruct(owner.clone())),
        ),
        (
            "read",
            ReceiverMode::Shared,
            vec![],
            Output::Value(ValueType::I32),
        ),
        (
            "update",
            ReceiverMode::Mutable,
            vec![ValueType::I32],
            Output::Unit,
        ),
    ]) {
        assert_eq!(method.path, owner.method_path(name));
        assert_eq!(method.call.generic_owner.as_ref(), Some(&owner));
        assert_eq!(method.call.receiver, receiver);
        assert_eq!(method.call.signature.parameters, parameters);
        assert_eq!(method.call.signature.output, output);
        let body = mir
            .functions
            .iter()
            .find(|f| f.name == method.path)
            .unwrap();
        assert_eq!(body.src_file_path, method.src_file_path);
        assert_eq!(
            body.trace_id,
            trace_id("generic_methods_fixture", &method.path)
        );
    }
}

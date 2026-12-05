use super::{ScratchCrate, driver, successful};
use rusty_unit_core::associated::{Catalog, ReceiverMode};
use rusty_unit_core::test_case::{Output, ValueType};
use std::fs;

#[test]
fn associated_catalog_is_opt_in_and_describes_only_supported_inherent_calls() {
    let fixture = ScratchCrate::fixture("associated", &["src/lib.rs"]);
    let path = fixture.0.join("analysis/methods.json");
    let compile = || {
        let mut command = driver();
        command.current_dir(&fixture.0).args([
            "--crate-name=associated_fixture",
            "--crate-type=lib",
            "--edition=2024",
            "--emit=metadata",
            "src/lib.rs",
        ]);
        command
    };
    successful(compile().output().unwrap());
    assert!(!path.exists());
    let export = || {
        compile()
            .env("RU_CRATE_NAME", "associated_fixture")
            .env("RU_ASSOCIATED_OUTPUT", &path)
            .output()
            .unwrap()
    };
    let output = successful(export());
    let diagnostics = String::from_utf8_lossy(&output.stderr);
    for (name, reason) in [
        ("private", "not public"),
        ("escapes", "unsupported return type"),
        ("takes_ref", "unsupported parameter type"),
        ("static_argument", "unsupported parameter type"),
        ("static_receiver", "unsupported receiver type"),
        ("boxed", "unsupported receiver type"),
        ("generic", "method-level generic parameters"),
        ("generic_impl", "exactly one explicit type parameter"),
        ("unsafe_method", "unsafe and async"),
        ("async_method", "unsafe and async"),
        ("trait_method", "trait impls"),
        ("hidden_field", "public i32/bool fields"),
        ("out_of_scope", "crate-root impls"),
    ] {
        assert!(
            diagnostics
                .lines()
                .any(|line| line.contains(name) && line.contains(reason)),
            "missing diagnostic for {name}: {diagnostics}"
        );
    }
    let bytes = fs::read(&path).unwrap();
    let catalog: Catalog = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(catalog.schema_version, 2);
    assert_eq!(catalog.name, "associated_fixture");
    let expected = [
        (
            "Point::compare",
            ReceiverMode::Shared,
            vec![ValueType::Reference {
                owner: "Point".into(),
                mutable: false,
            }],
            Output::Value(ValueType::Bool),
        ),
        (
            "Point::copy_from",
            ReceiverMode::Mutable,
            vec![ValueType::Reference {
                owner: "Point".into(),
                mutable: true,
            }],
            Output::Unit,
        ),
        (
            "Point::finish",
            ReceiverMode::Owned,
            vec![],
            Output::Value(ValueType::I32),
        ),
        (
            "Point::new",
            ReceiverMode::Static,
            vec![ValueType::I32],
            Output::Value(ValueType::Struct("Point".into())),
        ),
        (
            "Point::read",
            ReceiverMode::Shared,
            vec![],
            Output::Value(ValueType::I32),
        ),
        (
            "Point::update",
            ReceiverMode::Mutable,
            vec![ValueType::I32],
            Output::Unit,
        ),
    ];
    assert_eq!(catalog.methods.len(), expected.len());
    for (method, (path, receiver, parameters, output)) in catalog.methods.iter().zip(expected) {
        assert_eq!(method.path, path);
        assert!(method.is_public);
        assert_eq!(
            method.src_file_path,
            fixture.0.join("src/lib.rs").to_str().unwrap()
        );
        assert_eq!(method.call.owner, "Point");
        assert_eq!(method.call.receiver, receiver);
        assert_eq!(method.call.signature.parameters, parameters);
        assert_eq!(method.call.signature.output, output);
    }
    successful(export());
    assert_eq!(fs::read(&path).unwrap(), bytes);
}

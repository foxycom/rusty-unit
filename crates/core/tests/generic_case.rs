use rusty_unit_core::associated::MethodSignatures;
use rusty_unit_core::generic::{GenericSignatures, Instantiation, ScalarArgument};
use rusty_unit_core::test_case::{
    Literal, Output, Signature, Signatures, Statement, Structs, TestCase, ValueType,
};

#[test]
fn generic_call_requires_the_approved_type_and_a_concrete_signature() {
    let generics = GenericSignatures::from([(
        "measure".into(),
        Instantiation {
            type_argument: ScalarArgument::I32,
            signature: Signature {
                parameters: vec![ValueType::I32],
                output: Output::Value(ValueType::I32),
            },
        },
    )]);
    let render = |program: &TestCase| {
        program.render_with_catalogs(
            &Signatures::new(),
            &Structs::new(),
            &MethodSignatures::new(),
            &generics,
        )
    };
    let program = TestCase::from_generic_inputs("measure", &[42], &generics).unwrap();
    assert_eq!(program.schema_version, 5);
    assert_eq!(
        render(&program).unwrap(),
        "let value_0: i32 = 42_i32;\nlet _ = crate::measure::<i32>(value_0);\n"
    );

    let mut invalid = program.clone();
    let Statement::GenericCall { type_argument, .. } = invalid.statements.last_mut().unwrap()
    else {
        unreachable!()
    };
    *type_argument = ScalarArgument::Bool;
    assert!(render(&invalid).unwrap_err().contains("not approved"));

    let mut invalid = program.clone();
    let Statement::Literal { value, .. } = &mut invalid.statements[0] else {
        unreachable!()
    };
    *value = Literal::Bool(true);
    assert!(render(&invalid).unwrap_err().contains("type mismatch"));

    let mut invalid = program.clone();
    let Statement::GenericCall { function, .. } = invalid.statements.last_mut().unwrap() else {
        unreachable!()
    };
    *function = "measure::<bool>".into();
    assert!(
        render(&invalid)
            .unwrap_err()
            .contains("valid crate-root path")
    );

    let mut old = program;
    old.schema_version = 4;
    assert!(render(&old).unwrap_err().contains("require IR v5"));
}

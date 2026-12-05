use rusty_unit_core::associated::{MethodSignature, MethodSignatures, ReceiverMode};
use rusty_unit_core::generic::{GenericStructType, ScalarArgument};
use rusty_unit_core::test_case::{
    Field, FieldValue, Literal, Output, Signature, Signatures, Statement, StructDefinition,
    Structs, TestCase, ValueId, ValueType,
};

#[test]
fn generic_method_receivers_match_the_exact_approved_owner() {
    let concrete = |type_argument| GenericStructType {
        path: "Packet".into(),
        type_argument,
    };
    let integer = concrete(ScalarArgument::I32);
    let boolean = concrete(ScalarArgument::Bool);
    let (value, packet, reading) = (ValueId(0), ValueId(1), ValueId(2));
    let definition = |ty| StructDefinition {
        fields: vec![Field {
            name: "value".into(),
            ty,
        }],
    };
    let structs = Structs::from([
        (integer.rust_path(), definition(ValueType::I32)),
        (boolean.rust_path(), definition(ValueType::Bool)),
    ]);
    let methods: MethodSignatures = [
        (
            "new",
            ReceiverMode::Static,
            vec![ValueType::I32],
            Output::Value(ValueType::GenericStruct(integer.clone())),
        ),
        (
            "read",
            ReceiverMode::Shared,
            vec![],
            Output::Value(ValueType::I32),
        ),
        ("finish", ReceiverMode::Owned, vec![], Output::Unit),
    ]
    .into_iter()
    .map(|(name, receiver, parameters, output)| {
        (
            integer.method_path(name),
            MethodSignature {
                owner: integer.rust_path(),
                generic_owner: Some(integer.clone()),
                receiver,
                signature: Signature { parameters, output },
            },
        )
    })
    .collect();
    let call = |function: &str, receiver, arguments, result| Statement::GenericAssociatedCall {
        owner: integer.clone(),
        function: function.into(),
        receiver,
        arguments,
        result,
    };
    let program = TestCase {
        schema_version: 7,
        statements: vec![
            Statement::Literal {
                result: value,
                value: Literal::I32(42),
            },
            call("new", None, vec![value], Some(packet)),
            call("read", Some(packet), vec![], Some(reading)),
            call("finish", Some(packet), vec![], None),
        ],
    };
    let render =
        |program: &TestCase| program.render_with_methods(&Signatures::new(), &structs, &methods);
    let rust = render(&program).unwrap();
    assert!(rust.contains("let value_1 = crate::Packet::<i32>::new(value_0);"));
    assert!(rust.contains("let value_2 = crate::Packet::<i32>::read(&value_1);"));

    let mut invalid = program.clone();
    invalid.statements[0] = Statement::Literal {
        result: value,
        value: Literal::Bool(true),
    };
    invalid.statements[1] = Statement::ConstructGeneric {
        result: packet,
        ty: boolean,
        fields: vec![FieldValue {
            name: "value".into(),
            value,
        }],
    };
    assert!(
        render(&invalid)
            .unwrap_err()
            .contains("argument type mismatch")
    );

    let mut invalid = program.clone();
    invalid
        .statements
        .push(call("finish", Some(packet), vec![], None));
    assert!(render(&invalid).unwrap_err().contains("use after move"));

    let mut old = program;
    old.schema_version = 6;
    assert!(render(&old).unwrap_err().contains("require IR v7"));
}

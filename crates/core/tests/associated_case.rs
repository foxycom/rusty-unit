use rusty_unit_core::associated::{MethodSignature, MethodSignatures, ReceiverMode};
use rusty_unit_core::test_case::{
    Literal, Output, Signature, Signatures, Statement, StructDefinition, Structs, TestCase,
    ValueId, ValueType,
};

fn catalogs() -> (MethodSignatures, Structs) {
    let owner = ValueType::Struct("Point".into());
    let methods = [
        (
            "Point::new",
            ReceiverMode::Static,
            vec![ValueType::I32],
            Output::Value(owner),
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
        (
            "Point::finish",
            ReceiverMode::Owned,
            vec![],
            Output::Value(ValueType::I32),
        ),
    ]
    .into_iter()
    .map(|(path, receiver, parameters, output)| {
        (
            path.into(),
            MethodSignature {
                generic_owner: None,
                owner: "Point".into(),
                receiver,
                signature: Signature { parameters, output },
            },
        )
    })
    .collect();
    let structs = ["Point", "Other"]
        .into_iter()
        .map(|owner| (owner.into(), StructDefinition { fields: vec![] }))
        .collect();
    (methods, structs)
}

fn call(name: &str, receiver: Option<u32>, args: &[u32], result: Option<u32>) -> Statement {
    Statement::AssociatedCall {
        function: format!("Point::{name}"),
        receiver: receiver.map(ValueId),
        arguments: args.iter().copied().map(ValueId).collect(),
        result: result.map(ValueId),
    }
}

fn sequence() -> TestCase {
    TestCase {
        schema_version: 3,
        statements: vec![
            Statement::Literal {
                result: ValueId(0),
                value: Literal::I32(1),
            },
            Statement::Literal {
                result: ValueId(1),
                value: Literal::I32(2),
            },
            call("new", None, &[0], Some(2)),
            call("read", Some(2), &[], Some(3)),
            call("update", Some(2), &[1], None),
            call("read", Some(2), &[], Some(4)),
            call("finish", Some(2), &[], None),
        ],
    }
}

#[test]
fn associated_calls_render_explicit_receiver_access() {
    let (methods, structs) = catalogs();
    let rust = sequence()
        .render_with_methods(&Signatures::new(), &structs, &methods)
        .unwrap();
    assert_eq!(
        rust,
        concat!(
            "let value_0: i32 = 1_i32;\n",
            "let value_1: i32 = 2_i32;\n",
            "let mut value_2 = crate::Point::new(value_0);\n",
            "let value_3 = crate::Point::read(&value_2);\n",
            "let _ = crate::Point::update(&mut value_2, value_1);\n",
            "let value_4 = crate::Point::read(&value_2);\n",
            "let _ = crate::Point::finish(value_2);\n",
        )
    );
}

#[test]
fn invalid_associated_calls_never_render() {
    let (methods, structs) = catalogs();
    let signatures = Signatures::new();
    let check = |program: TestCase, expected: &str| {
        let error = program
            .render_with_methods(&signatures, &structs, &methods)
            .unwrap_err();
        assert!(error.contains(expected), "{error}");
    };
    for (index, replacement, expected) in [
        (
            3,
            call("read", None, &[], None),
            "invalid receiver presence",
        ),
        (
            2,
            call("new", Some(0), &[0], Some(2)),
            "invalid receiver presence",
        ),
        (
            2,
            Statement::Construct {
                result: ValueId(2),
                name: "Other".into(),
                fields: vec![],
            },
            "type mismatch",
        ),
        (
            4,
            call("update", Some(2), &[], None),
            "wrong argument count",
        ),
        (4, call("update", Some(2), &[2], None), "borrowed receiver"),
        (
            4,
            call("update", Some(2), &[1], Some(4)),
            "return value cannot be bound",
        ),
        (
            5,
            call("nonexistent", Some(2), &[], None),
            "unknown associated function",
        ),
    ] {
        let mut program = sequence();
        program.statements[index] = replacement;
        check(program, expected);
    }
    for repeated in ["read", "finish"] {
        let mut program = sequence();
        program.statements.push(call(repeated, Some(2), &[], None));
        check(program, "use after move");
    }
    let mut previous_version = sequence();
    previous_version.schema_version = 2;
    check(previous_version, "associated calls require IR v3");
}

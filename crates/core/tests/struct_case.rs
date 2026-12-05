use rusty_unit_core::test_case::{
    Field, FieldValue, Literal, Output, Signature, Signatures, Statement as S, StructDefinition,
    Structs, TestCase, ValueId as V, ValueType as T,
};

fn catalog() -> (Signatures, Structs) {
    let signatures = [
        (
            "take".into(),
            Signature {
                parameters: vec![T::Struct("Point".into())],
                output: Output::Unit,
            },
        ),
        (
            "two".into(),
            Signature {
                parameters: vec![T::Struct("Point".into()), T::Struct("Point".into())],
                output: Output::Unit,
            },
        ),
    ]
    .into();
    let structs = [(
        "Point".into(),
        StructDefinition {
            fields: vec![
                Field {
                    name: "x".into(),
                    ty: T::I32,
                },
                Field {
                    name: "enabled".into(),
                    ty: T::Bool,
                },
            ],
        },
    )]
    .into();
    (signatures, structs)
}

#[test]
fn construct_and_consume_once_renders_typed_fields() {
    let (signatures, structs) = catalog();
    let program = TestCase::from_inputs("take", &[i32::MIN, 1], &signatures, &structs).unwrap();
    assert_eq!(program.schema_version, 2);
    let source = program.render_with_structs(&signatures, &structs).unwrap();
    assert!(source.contains("crate::Point { x: value_0, enabled: value_1 }"));
    assert!(source.contains("crate::take(value_2)"));
    assert!(TestCase::from_inputs("take", &[1], &signatures, &structs).is_err());
    assert!(TestCase::from_inputs("take", &[1, 0, 9], &signatures, &structs).is_err());
}

#[test]
fn consumed_struct_cannot_be_used_again_even_in_the_same_call() {
    let (signatures, structs) = catalog();
    let mut program = TestCase::from_inputs("take", &[1, 0], &signatures, &structs).unwrap();
    program.statements.push(S::Call {
        function: "take".into(),
        arguments: vec![V(2)],
        result: None,
    });
    assert!(
        program
            .validate_with_structs(&signatures, &structs)
            .unwrap_err()
            .contains("use after move")
    );
    program.statements.pop();
    *program.statements.last_mut().unwrap() = S::Call {
        function: "two".into(),
        arguments: vec![V(2), V(2)],
        result: None,
    };
    assert!(
        program
            .render_with_structs(&signatures, &structs)
            .unwrap_err()
            .contains("use after move")
    );
}

#[test]
fn incorrect_fields_unknown_types_and_v1_structs_are_rejected() {
    let (signatures, structs) = catalog();
    for fields in [
        vec![FieldValue {
            name: "x".into(),
            value: V(0),
        }],
        vec![
            FieldValue {
                name: "x".into(),
                value: V(0),
            },
            FieldValue {
                name: "x".into(),
                value: V(0),
            },
        ],
        vec![
            FieldValue {
                name: "x".into(),
                value: V(1),
            },
            FieldValue {
                name: "enabled".into(),
                value: V(0),
            },
        ],
        vec![
            FieldValue {
                name: "missing".into(),
                value: V(0),
            },
            FieldValue {
                name: "enabled".into(),
                value: V(1),
            },
        ],
    ] {
        let program = TestCase {
            schema_version: 2,
            statements: vec![
                S::Literal {
                    result: V(0),
                    value: Literal::I32(1),
                },
                S::Literal {
                    result: V(1),
                    value: Literal::Bool(true),
                },
                S::Construct {
                    result: V(2),
                    name: "Point".into(),
                    fields,
                },
            ],
        };
        assert!(
            program
                .validate_with_structs(&signatures, &structs)
                .is_err()
        );
    }
    let mut program = TestCase::from_inputs("take", &[1, 1], &signatures, &structs).unwrap();
    program.schema_version = 1;
    assert!(
        program
            .validate_with_structs(&signatures, &structs)
            .is_err()
    );
    program.schema_version = 2;
    assert!(
        program
            .validate_with_structs(&signatures, &Structs::new())
            .is_err()
    );
}

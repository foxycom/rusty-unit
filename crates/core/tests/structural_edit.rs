use rusty_unit_core::test_case::{
    Field, FieldValue, Literal, Output, Signature, Signatures, Statement, StructDefinition,
    Structs, TestCase, ValueId, ValueType,
};

fn fixture() -> (TestCase, Signatures, Structs) {
    let signature = |parameters, output| Signature { parameters, output };
    let calls = Signatures::from([
        (
            "read".into(),
            signature(
                vec![ValueType::Reference {
                    owner: "Point".into(),
                    mutable: false,
                }],
                Output::Value(ValueType::I32),
            ),
        ),
        (
            "record".into(),
            signature(vec![ValueType::I32], Output::Unit),
        ),
        (
            "consume".into(),
            signature(vec![ValueType::Struct("Point".into())], Output::Unit),
        ),
    ]);
    let structs = Structs::from([(
        "Point".into(),
        StructDefinition {
            fields: vec![Field {
                name: "x".into(),
                ty: ValueType::I32,
            }],
        },
    )]);
    let call = |function: &str, argument, result: Option<u32>| Statement::Call {
        function: function.into(),
        arguments: vec![ValueId(argument)],
        result: result.map(ValueId),
    };
    let program = TestCase {
        schema_version: 4,
        statements: vec![
            Statement::Literal {
                result: ValueId(0),
                value: Literal::I32(5),
            },
            Statement::Construct {
                result: ValueId(1),
                name: "Point".into(),
                fields: vec![FieldValue {
                    name: "x".into(),
                    value: ValueId(0),
                }],
            },
            Statement::BeginScope,
            Statement::Borrow {
                result: ValueId(2),
                source: ValueId(1),
                mutable: false,
            },
            call("read", 2, Some(3)),
            call("record", 3, None),
            Statement::EndScope,
            call("consume", 1, None),
        ],
    };
    (program, calls, structs)
}

#[test]
fn insertion_remaps_fields_call_results_and_borrows_without_reusing_moved_values() {
    let (parent, signatures, structs) = fixture();
    let inserted = parent.insert_independent(3, &parent, 16).unwrap();
    let rust = inserted.render_with_structs(&signatures, &structs).unwrap();
    for line in [
        "let value_5 = crate::Point { x: value_4 };",
        "let value_6 = &value_5;",
        "let value_7 = crate::read(value_6);",
        "let _ = crate::record(value_7);",
        "let _ = crate::consume(value_5);",
        "let _ = crate::consume(value_1);",
    ] {
        assert!(rust.contains(line), "{rust}");
    }
    assert!(parent.insert_independent(0, &parent, 15).is_none());
    assert!(parent.insert_independent(9, &parent, 16).is_none());
}

#[test]
fn deleting_a_definition_removes_transitive_users_but_keeps_scope_pairs() {
    let (parent, signatures, structs) = fixture();
    assert!(parent.remove_with_dependents(2).is_none());
    let no_read = parent.remove_with_dependents(4).unwrap();
    no_read
        .validate_with_structs(&signatures, &structs)
        .unwrap();
    let calls: Vec<_> = no_read
        .statements
        .iter()
        .filter_map(Statement::call_path)
        .collect();
    assert_eq!(calls, ["consume"]);

    let removed = parent.remove_with_dependents(1).unwrap();
    removed
        .validate_with_structs(&signatures, &structs)
        .unwrap();
    assert_eq!(removed.statements.len(), 3);
    assert_eq!(
        removed.statements[1..],
        [Statement::BeginScope, Statement::EndScope]
    );
}

#[test]
fn crossover_swaps_closed_scoped_fragments_and_rejects_split_dependencies() {
    let (parent, signatures, structs) = fixture();
    let size = parent.statements.len();
    let fragment = |value| {
        let mut fragment = parent.clone();
        fragment.statements[0] = Statement::Literal {
            result: ValueId(0),
            value: Literal::I32(value),
        };
        fragment
    };
    let left = parent
        .insert_independent(size, &fragment(11), size * 2)
        .unwrap();
    let donor = fragment(23)
        .insert_independent(size, &fragment(-9), size * 2)
        .unwrap();
    let child = left.crossover_at(size, &donor, size, size * 2).unwrap();
    assert_eq!(child.statements.len(), size * 2);
    assert_eq!(child.statements[..size], parent.statements);
    assert_eq!(
        child.statements[size],
        Statement::Literal {
            result: ValueId(8),
            value: Literal::I32(-9),
        }
    );
    child.validate_with_structs(&signatures, &structs).unwrap();
    assert!(
        left.crossover_at(size, &donor, size, size * 2 - 1)
            .is_none()
    );
    assert!(left.crossover_at(4, &donor, size, size * 2).is_none());
    assert!(
        left.crossover_at(size, &donor, size + 4, size * 2)
            .is_none()
    );
    assert!(
        left.crossover_at(size, &donor, size + 2, size * 2)
            .is_none()
    );
}

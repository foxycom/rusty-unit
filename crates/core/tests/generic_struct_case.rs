use rusty_unit_core::generic::{GenericStructType, ScalarArgument};
use rusty_unit_core::test_case::{
    Field, Output, Signature, Signatures, Statement, StructDefinition, Structs, TestCase, ValueType,
};

#[test]
fn concrete_generic_structs_have_distinct_fields_and_are_moved_by_value() {
    let concrete = |type_argument| GenericStructType {
        path: "Packet".into(),
        type_argument,
    };
    let i32_packet = concrete(ScalarArgument::I32);
    let bool_packet = concrete(ScalarArgument::Bool);
    let fields = |ty| StructDefinition {
        fields: vec![Field {
            name: "payload".into(),
            ty,
        }],
    };
    let structs = Structs::from([
        (i32_packet.rust_path(), fields(ValueType::I32)),
        (bool_packet.rust_path(), fields(ValueType::Bool)),
    ]);
    let signature = |ty| Signature {
        parameters: vec![ValueType::GenericStruct(ty)],
        output: Output::Unit,
    };
    let signatures = Signatures::from([
        ("take_i32".into(), signature(i32_packet)),
        ("take_bool".into(), signature(bool_packet.clone())),
    ]);
    let valid = TestCase::from_inputs("take_i32", &[7], &signatures, &structs).unwrap();
    assert_eq!(valid.schema_version, 6);
    assert_eq!(
        valid.render_with_structs(&signatures, &structs).unwrap(),
        concat!(
            "let value_0: i32 = 7_i32;\n",
            "let value_1 = crate::Packet::<i32> { payload: value_0 };\n",
            "let _ = crate::take_i32(value_1);\n",
        )
    );
    let boolean = TestCase::from_inputs("take_bool", &[1], &signatures, &structs).unwrap();
    assert!(
        boolean
            .render_with_structs(&signatures, &structs)
            .unwrap()
            .contains("Packet::<bool>")
    );
    let check = |program: &TestCase, expected| {
        let error = program
            .validate_with_structs(&signatures, &structs)
            .unwrap_err();
        assert!(error.contains(expected), "{error}");
    };

    let mut invalid = valid.clone();
    invalid
        .statements
        .push(invalid.statements.last().unwrap().clone());
    check(&invalid, "use after move");

    let mut invalid = valid.clone();
    let Statement::Call { function, .. } = invalid.statements.last_mut().unwrap() else {
        unreachable!()
    };
    *function = "take_bool".into();
    check(&invalid, "argument type mismatch");

    let mut invalid = valid.clone();
    let Statement::ConstructGeneric { ty, .. } = &mut invalid.statements[1] else {
        unreachable!()
    };
    *ty = bool_packet;
    check(&invalid, "argument type mismatch");

    let mut invalid = valid;
    invalid.schema_version = 5;
    check(&invalid, "requires IR v6");
}

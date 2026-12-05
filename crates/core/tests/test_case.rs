use rusty_unit_core::test_case::{
    Literal, Output, ScalarType as Ty, Signature, Signatures, Statement as S, TestCase,
    ValueId as V,
};

fn signatures() -> Signatures {
    [
        (
            "identity".into(),
            Signature {
                parameters: vec![Ty::I32],
                output: Output::Value(Ty::I32),
            },
        ),
        (
            "consume".into(),
            Signature {
                parameters: vec![Ty::Bool],
                output: Output::Unit,
            },
        ),
        (
            "opaque".into(),
            Signature {
                parameters: vec![],
                output: Output::DiscardOnly,
            },
        ),
    ]
    .into()
}
fn case(statements: Vec<S>) -> TestCase {
    TestCase {
        schema_version: 1,
        statements,
    }
}

#[test]
fn string_literals_escape_rust_syntax_and_opaque_results_cannot_bind() {
    let signatures = [(
        "parser::parse".into(),
        Signature {
            parameters: vec![Ty::Str],
            output: Output::DiscardOnly,
        },
    )]
    .into();
    let input = "föo\"\\\n\0";
    let program = TestCase::from_string_input("parser::parse", input.into(), &signatures).unwrap();
    assert_eq!(program.schema_version, 8);
    let mut decoded = program;
    assert_eq!(
        decoded.render_rust(&signatures).unwrap(),
        format!("let value_0: &str = {input:?};\nlet _ = crate::parser::parse(value_0);\n")
    );
    decoded.schema_version = 7;
    assert!(
        decoded
            .render_rust(&signatures)
            .unwrap_err()
            .contains("IR v8")
    );
    decoded.schema_version = 8;
    let S::Call { result, .. } = &mut decoded.statements[1] else {
        unreachable!();
    };
    *result = Some(V(1));
    assert!(
        decoded
            .render_rust(&signatures)
            .unwrap_err()
            .contains("return value cannot be bound")
    );
}

#[test]
fn scalars_are_reusable_and_call_results_are_typed() {
    let program = case(vec![
        S::Literal {
            result: V(0),
            value: Literal::I32(i32::MIN),
        },
        S::Call {
            function: "identity".into(),
            arguments: vec![V(0)],
            result: Some(V(1)),
        },
        S::Call {
            function: "identity".into(),
            arguments: vec![V(0)],
            result: Some(V(2)),
        },
        S::Call {
            function: "identity".into(),
            arguments: vec![V(1)],
            result: None,
        },
    ]);
    assert!(program.validate(&signatures()).is_ok());
    let text = program.render_rust(&signatures()).unwrap();
    assert!(text.contains("-2147483648_i32"));
    assert!(text.contains("let value_1 = crate::identity(value_0)"));
}

#[test]
fn invalid_programs_never_render() {
    let programs = [
        case(vec![S::Call {
            function: "identity".into(),
            arguments: vec![V(0)],
            result: None,
        }]),
        case(vec![
            S::Literal {
                result: V(0),
                value: Literal::Bool(true),
            },
            S::Call {
                function: "identity".into(),
                arguments: vec![V(0)],
                result: None,
            },
        ]),
        case(vec![
            S::Literal {
                result: V(0),
                value: Literal::I32(1),
            },
            S::Literal {
                result: V(0),
                value: Literal::I32(2),
            },
        ]),
        case(vec![S::Call {
            function: "identity".into(),
            arguments: vec![],
            result: None,
        }]),
        case(vec![S::Call {
            function: "missing".into(),
            arguments: vec![],
            result: None,
        }]),
        case(vec![S::Call {
            function: "opaque".into(),
            arguments: vec![],
            result: Some(V(0)),
        }]),
        case(vec![
            S::Literal {
                result: V(0),
                value: Literal::Bool(true),
            },
            S::Call {
                function: "consume".into(),
                arguments: vec![V(0)],
                result: Some(V(1)),
            },
        ]),
    ];
    for program in programs {
        assert!(program.render_rust(&signatures()).is_err());
    }
    assert!(
        TestCase {
            schema_version: 99,
            statements: vec![]
        }
        .validate(&signatures())
        .is_err()
    );
}

#[test]
fn callable_paths_cannot_inject_source() {
    for name in [
        "",
        "_",
        "fn",
        "r#self",
        "::identity",
        "a::",
        "x(); panic!()",
        "identity::<i32>",
    ] {
        let registry = [(
            name.into(),
            Signature {
                parameters: vec![Ty::I32],
                output: Output::Unit,
            },
        )]
        .into();
        assert!(
            TestCase::i32_call(name, &[1])
                .unwrap()
                .render_rust(&registry)
                .is_err(),
            "{name}"
        );
    }
    let name = "module::r#type";
    let registry = [(
        name.into(),
        Signature {
            parameters: vec![Ty::I32],
            output: Output::DiscardOnly,
        },
    )]
    .into();
    assert!(
        TestCase::i32_call(name, &[1])
            .unwrap()
            .render_rust(&registry)
            .is_ok()
    );
}

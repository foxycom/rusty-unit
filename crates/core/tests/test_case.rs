use rusty_unit_core::test_case::{
    Literal, Output, ResultExpectation, ScalarType as Ty, Signature, Signatures, Statement as S,
    TestCase, ValueId as V,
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

#[test]
fn result_status_assertions_require_ir_v9_and_result_output() {
    let status_sigs: Signatures = [(
        "parser::parse".into(),
        Signature {
            parameters: vec![Ty::Str],
            output: Output::ResultStatus,
        },
    )]
    .into();
    let ok_program = TestCase::from_checked_string_input(
        "parser::parse",
        "1s".into(),
        ResultExpectation::Ok,
        &status_sigs,
    )
    .unwrap();
    assert_eq!(ok_program.schema_version, 9);
    assert_eq!(
        ok_program.render_rust(&status_sigs).unwrap(),
        "let value_0: &str = \"1s\";\nassert!(matches!(crate::parser::parse(value_0), ::core::result::Result::Ok(_)), \"parser::parse: expected Ok\");\n"
    );

    let err_program = TestCase::from_checked_string_input(
        "parser::parse",
        "bad".into(),
        ResultExpectation::Err,
        &status_sigs,
    )
    .unwrap();
    assert_eq!(err_program.schema_version, 9);
    assert!(
        err_program
            .render_rust(&status_sigs)
            .unwrap()
            .contains("::core::result::Result::Err(_)")
    );

    let mut downgraded = ok_program;
    downgraded.schema_version = 8;
    assert!(
        downgraded
            .render_rust(&status_sigs)
            .unwrap_err()
            .contains("IR v9")
    );

    let opaque_sigs: Signatures = [(
        "parser::parse".into(),
        Signature {
            parameters: vec![Ty::Str],
            output: Output::DiscardOnly,
        },
    )]
    .into();
    assert!(
        TestCase::from_checked_string_input(
            "parser::parse",
            "1s".into(),
            ResultExpectation::Ok,
            &opaque_sigs,
        )
        .unwrap_err()
        .contains("standard Result")
    );
}

#[test]
fn duration_assertions_require_ir_v10_standard_duration_and_normalized_nanos() {
    let duration_sigs: Signatures = [(
        "duration::parse_duration".into(),
        Signature {
            parameters: vec![Ty::Str],
            output: Output::ResultDuration,
        },
    )]
    .into();
    let expected = ResultExpectation::Duration {
        seconds: 1,
        nanoseconds: 500_000_000,
    };
    let program = TestCase::from_checked_string_input(
        "duration::parse_duration",
        "1.5s".into(),
        expected,
        &duration_sigs,
    )
    .unwrap();
    assert_eq!(program.schema_version, 10);
    assert_eq!(
        program.render_rust(&duration_sigs).unwrap(),
        "let value_0: &str = \"1.5s\";\nassert_eq!(crate::duration::parse_duration(value_0).ok(), ::core::option::Option::Some(::core::time::Duration::new(1_u64, 500000000_u32)), \"duration::parse_duration: unexpected duration\");\n"
    );

    let plain_on_duration =
        TestCase::from_string_input("duration::parse_duration", "1s".into(), &duration_sigs)
            .unwrap();
    assert_eq!(plain_on_duration.schema_version, 10);

    let ok_on_duration = TestCase::from_checked_string_input(
        "duration::parse_duration",
        "1s".into(),
        ResultExpectation::Ok,
        &duration_sigs,
    )
    .unwrap();
    assert_eq!(ok_on_duration.schema_version, 10);

    let mut downgraded = program;
    downgraded.schema_version = 9;
    assert!(
        downgraded
            .render_rust(&duration_sigs)
            .unwrap_err()
            .contains("IR v10")
    );

    assert!(
        TestCase::from_checked_string_input(
            "duration::parse_duration",
            "1.5s".into(),
            ResultExpectation::Duration {
                seconds: 1,
                nanoseconds: 1_000_000_000,
            },
            &duration_sigs,
        )
        .unwrap_err()
        .contains("nanoseconds must be less than 1000000000")
    );

    let status_sigs: Signatures = [(
        "duration::parse_duration".into(),
        Signature {
            parameters: vec![Ty::Str],
            output: Output::ResultStatus,
        },
    )]
    .into();
    assert!(
        TestCase::from_checked_string_input(
            "duration::parse_duration",
            "1.5s".into(),
            expected,
            &status_sigs,
        )
        .unwrap_err()
        .contains("IR v10 and Result<Duration, _>")
    );
}

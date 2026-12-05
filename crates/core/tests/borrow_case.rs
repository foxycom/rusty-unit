use rusty_unit_core::test_case::{
    Output, Signature, Signatures, Statement, StructDefinition, Structs, TestCase, ValueId,
    ValueType,
};

fn catalogs() -> (Signatures, Structs) {
    let reference = |mutable| ValueType::Reference {
        owner: "Point".into(),
        mutable,
    };
    let signatures = [
        ("read", vec![reference(false)]),
        ("update", vec![reference(true)]),
        ("pair", vec![reference(true), reference(true)]),
        ("finish", vec![ValueType::Struct("Point".into())]),
    ]
    .into_iter()
    .map(|(name, parameters)| {
        (
            name.into(),
            Signature {
                parameters,
                output: Output::Unit,
            },
        )
    })
    .collect();
    let structs = Structs::from([("Point".into(), StructDefinition { fields: vec![] })]);
    (signatures, structs)
}

fn point(result: u32) -> Statement {
    Statement::Construct {
        result: ValueId(result),
        name: "Point".into(),
        fields: vec![],
    }
}

fn borrow(result: u32, source: u32, mutable: bool) -> Statement {
    Statement::Borrow {
        result: ValueId(result),
        source: ValueId(source),
        mutable,
    }
}

fn call(function: &str, args: &[u32]) -> Statement {
    Statement::Call {
        function: function.into(),
        arguments: args.iter().copied().map(ValueId).collect(),
        result: None,
    }
}

fn program(steps: impl IntoIterator<Item = Statement>) -> TestCase {
    TestCase {
        schema_version: 4,
        statements: std::iter::once(point(0)).chain(steps).collect(),
    }
}

#[test]
fn nested_reborrows_release_their_sources_and_render_valid_access() {
    use Statement::{BeginScope, EndScope};
    let (signatures, structs) = catalogs();
    let program = program([
        BeginScope,
        borrow(1, 0, false),
        call("read", &[1]),
        BeginScope,
        borrow(2, 1, false),
        call("read", &[2]),
        EndScope,
        call("read", &[1]),
        EndScope,
        BeginScope,
        borrow(3, 0, true),
        BeginScope,
        borrow(4, 3, false),
        call("read", &[4]),
        EndScope,
        BeginScope,
        borrow(5, 3, true),
        call("update", &[5]),
        EndScope,
        call("update", &[3]),
        EndScope,
        call("finish", &[0]),
    ]);
    let rust = program.render_with_structs(&signatures, &structs).unwrap();
    for expected in [
        "let mut value_0 = crate::Point",
        "let value_1 = &value_0;",
        "let value_2 = &*value_1;",
        "let value_4 = &*value_3;",
        "let value_5 = &mut *value_3;",
        "crate::update(&mut *value_5);",
        "crate::finish(value_0);",
    ] {
        assert!(rust.contains(expected), "{rust}");
    }
}

#[test]
fn rejects_conflicting_dangling_and_consumed_borrows() {
    use Statement::{BeginScope, EndScope};
    let (signatures, structs) = catalogs();
    for (steps, expected) in [
        (
            vec![borrow(1, 0, false), borrow(2, 0, true)],
            "conflicting borrow",
        ),
        (
            vec![borrow(1, 0, true), borrow(2, 0, false)],
            "conflicting borrow",
        ),
        (
            vec![borrow(1, 0, false), call("finish", &[0])],
            "conflicting borrow",
        ),
        (
            vec![call("finish", &[0]), borrow(1, 0, false)],
            "use after move",
        ),
        (
            vec![
                BeginScope,
                point(1),
                borrow(2, 1, false),
                EndScope,
                call("read", &[2]),
            ],
            "out of scope",
        ),
        (
            vec![BeginScope, point(1), EndScope, borrow(2, 1, false)],
            "out of scope",
        ),
        (
            vec![borrow(1, 0, false), borrow(2, 1, true)],
            "unsupported borrow source",
        ),
        (
            vec![
                borrow(1, 0, true),
                borrow(2, 1, false),
                call("update", &[1]),
                call("read", &[2]),
            ],
            "conflicting borrow",
        ),
        (
            vec![borrow(1, 0, true), call("pair", &[1, 1])],
            "duplicate mutable reference",
        ),
        (vec![BeginScope], "unclosed borrow scope"),
        (vec![EndScope], "no scope to end"),
    ] {
        let error = program(steps)
            .validate_with_structs(&signatures, &structs)
            .unwrap_err();
        assert!(error.contains(expected), "expected {expected}: {error}");
    }
    let mut previous = program([borrow(1, 0, false), call("read", &[1])]);
    previous.schema_version = 3;
    let error = previous
        .validate_with_structs(&signatures, &structs)
        .unwrap_err();
    assert!(error.contains("require IR v4"), "{error}");
}

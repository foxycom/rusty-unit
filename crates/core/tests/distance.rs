use rusty_unit_core::distance::{MAX_DISTANCE, Operator, int_distances};

#[test]
fn all_operators_preserve_truth_and_exact_integer_extremes() {
    let values = [i32::MIN, i32::MIN + 1, -1, 0, 1, i32::MAX - 1, i32::MAX];
    for op in [
        Operator::Eq,
        Operator::Ne,
        Operator::Lt,
        Operator::Le,
        Operator::Gt,
        Operator::Ge,
    ] {
        for left in values {
            for right in values {
                for negated in [false, true] {
                    let (left, right) = (i128::from(left), i128::from(right));
                    let actual = op.evaluate(left, right) ^ negated;
                    let d = int_distances(op, left, right, negated, actual);
                    assert!(d.precise);
                    assert_eq!(d.when_true == 0, actual);
                    assert_eq!(d.when_false == 0, !actual);
                    assert!(d.when_true.max(d.when_false) <= 1_u64 << 32);
                }
            }
        }
    }
    assert_eq!(
        int_distances(
            Operator::Lt,
            i128::from(i32::MAX),
            i128::from(i32::MIN),
            false,
            false
        )
        .when_true,
        1_u64 << 32
    );
    assert_eq!(
        int_distances(
            Operator::Eq,
            i128::from(i32::MIN),
            i128::from(i32::MAX),
            false,
            false
        )
        .when_true,
        u32::MAX as u64
    );
}

#[test]
fn distances_decrease_to_zero_and_inconsistent_provenance_falls_back() {
    let distances: Vec<_> = [30, 11, 10, 9]
        .into_iter()
        .map(|x| int_distances(Operator::Lt, i128::from(x), 10, false, x < 10).when_true)
        .collect();
    assert_eq!(distances, [21, 2, 1, 0]);
    let d = int_distances(Operator::Lt, 30, 10, false, true);
    assert!(!d.precise);
    assert_eq!((d.when_true, d.when_false), (0, 1));
}

#[test]
fn wide_operands_stay_exact_until_the_distance_bound_is_reached() {
    // Values of every supported integer type convert losslessly to i128.
    let d = int_distances(Operator::Gt, i128::from(u64::MAX), 0, false, true);
    assert!(d.precise);
    assert_eq!((d.when_true, d.when_false), (0, MAX_DISTANCE));
    // Differences beyond the bound clamp instead of escaping the trace format.
    let d = int_distances(Operator::Eq, i128::MAX, i128::MIN, false, false);
    assert!(d.precise);
    assert_eq!((d.when_true, d.when_false), (1_u64 << 32, 0));
    let d = int_distances(Operator::Ne, i128::from(u64::MAX), i128::MIN, false, true);
    assert!(d.precise);
    assert_eq!((d.when_true, d.when_false), (0, 1_u64 << 32));
    let d = int_distances(Operator::Ge, i128::MAX, i128::MIN, false, true);
    assert_eq!((d.when_true, d.when_false), (0, MAX_DISTANCE));
    let trace = format!("branch 7 42 0 1 2 {} {} 1", d.when_true, d.when_false);
    assert!(rusty_unit_core::feedback::parse_trace(&trace).is_ok());
}

#[test]
fn malformed_or_out_of_range_feedback_is_rejected() {
    use rusty_unit_core::feedback::parse_trace;
    for text in [
        "unknown record",
        "-1 42 0",
        "branch 7 42 0 1 2 0 0 1",
        "branch 7 42 0 1 1 0 1 1",
        "branch 7 42 0 1 2 0 2 0",
        "branch 7 42 0 1 2 0 4294967297 1",
        "branch 7 42 0 1 2 0 1 2",
        "match 7 42 0 1 4294967296",
        "match 7 42 0 1 -1",
        "match 7 42 0 1",
    ] {
        assert!(
            parse_trace(text).is_err(),
            "accepted invalid feedback: {text}"
        );
    }
}

#[test]
fn fitness_uses_best_observation_but_not_missing_or_mismatched_feedback() {
    use rusty_unit_core::{
        feedback::{BranchGoal, branch_fitness, parse_trace},
        graph::control_dependence,
        mir_model::{Branch, Function},
    };
    let function = Function {
        name: "branch".into(),
        global_id: "branch".into(),
        trace_id: 42,
        src_file_path: String::new(),
        entry: 0,
        blocks: Vec::new(),
        edges: Vec::new(),
        control_dependence: control_dependence(&[vec![1, 2], vec![], vec![]], 0),
        branches: vec![Branch {
            block: 0,
            true_target: 1,
            false_target: 2,
            strategy: "int_comparison".into(),
            operator: Some("lt".into()),
            negated: false,
        }],
        match_arms: vec![],
    };
    let goal = BranchGoal {
        source: 0,
        outcome: true,
    };
    for text in [
        "7 42 0",
        "branch 7 42 0 1 2 2 0 1",
        "7 42 0\nbranch 7 42 0 2 3 2 0 1",
    ] {
        let feedback = parse_trace(text).unwrap();
        assert!(branch_fitness(&function, goal, &feedback[&7]).is_none());
    }
    let feedback = parse_trace("7 42 0\nbranch 7 42 0 1 2 2 0 1\nbranch 7 42 0 1 2 0 1 1").unwrap();
    let fitness = branch_fitness(&function, goal, &feedback[&7]).unwrap();
    assert_eq!(fitness.score, 0.0);
    assert!(fitness.precise);
}

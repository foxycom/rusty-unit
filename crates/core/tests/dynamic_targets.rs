use rusty_unit_core::feedback::{BranchGoalId, branch_goal_dependencies};
use rusty_unit_core::graph::{ControlDependence, ControlEdge, ControlRequirement};
use rusty_unit_core::mir_model::{Branch, Function};

#[test]
fn dynamic_dependencies_keep_labeled_acyclic_chains_only() {
    let branch = |block, true_target, false_target| Branch {
        block,
        true_target,
        false_target,
        strategy: "boolean_fallback".into(),
        operator: None,
        negated: false,
    };
    let requirement = |controller, dependent, successor| ControlRequirement {
        controller,
        dependent,
        successor,
    };
    let mut function = Function {
        name: "target".into(),
        global_id: "target".into(),
        trace_id: 1,
        src_file_path: String::new(),
        entry: 0,
        blocks: Vec::new(),
        edges: Vec::new(),
        control_dependence: ControlDependence {
            status: "complete".into(),
            reachable_blocks: (0..10).collect(),
            nonterminating_blocks: Vec::new(),
            edges: vec![ControlEdge {
                controller: 0,
                dependent: 8,
            }],
            requirements: vec![
                requirement(0, 1, 1),
                requirement(0, 2, 2),
                requirement(1, 3, 3),
                requirement(1, 4, 4),
                requirement(2, 4, 4),
                requirement(4, 5, 5),
                requirement(6, 7, 7),
                requirement(7, 6, 6),
            ],
        },
        branches: vec![
            branch(0, 1, 2),
            branch(1, 3, 4),
            branch(2, 4, 9),
            branch(3, 9, 8),
            branch(4, 5, 9),
            branch(5, 9, 8),
            branch(6, 7, 9),
            branch(7, 6, 9),
            branch(8, 9, 2),
        ],
        match_arms: vec![],
    };
    let id = |source_block, outcome| BranchGoalId {
        function_id: 1,
        source_block,
        outcome,
    };
    let graph = branch_goal_dependencies(&function);
    assert_eq!(graph.len(), 8);
    for outcome in [false, true] {
        assert_eq!(graph[&id(0, outcome)], None);
        assert_eq!(graph[&id(1, outcome)], Some(id(0, true)));
        assert_eq!(graph[&id(2, outcome)], Some(id(0, false)));
        assert_eq!(graph[&id(3, outcome)], Some(id(1, true)));
    }
    function.control_dependence.status = "unavailable".into();
    assert!(branch_goal_dependencies(&function).is_empty());
}

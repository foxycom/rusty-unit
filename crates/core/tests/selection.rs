use std::collections::{BTreeMap, BTreeSet};

use rusty_unit_core::feedback::BranchGoalId;
use rusty_unit_core::selection::{
    FitnessVector, Individual, preference_fronts, sort_by_subvector_dominance,
};

#[test]
fn preference_front_precedes_pareto_fronts_and_unknown_is_not_a_zero() {
    let a = BranchGoalId {
        function_id: 1,
        source_block: 0,
        outcome: true,
    };
    let b = BranchGoalId {
        source_block: 1,
        ..a
    };
    let goals = BTreeSet::from([a, b]);
    let distances = |left, right| BTreeMap::from([(a, (0, left)), (b, (0, right))]);
    let vectors: [FitnessVector; 8] = [
        distances(1, 8), // A winner, but longer than candidate 7
        distances(8, 1), // B winner
        distances(3, 5), // incomparable with 4
        distances(5, 3),
        distances(6, 6), // dominated by 3 and 4
        BTreeMap::new(), // no preference winner, dominated by any measured vector
        distances(1, 8),
        distances(6, 6), // identical fitness sorts by ID after length
    ];
    let candidates: Vec<_> = vectors
        .iter()
        .enumerate()
        .rev()
        .map(|(index, fitness)| Individual {
            id: index as u64 + 1,
            statements: if index == 0 { 3 } else { 2 },
            fitness,
        })
        .collect();
    assert_eq!(
        preference_fronts(&candidates, &goals),
        [vec![2, 7], vec![3, 4, 1], vec![5, 8], vec![6]],
    );
    assert_eq!(
        preference_fronts(&candidates, &BTreeSet::new()),
        [vec![], vec![2, 3, 4, 5, 6, 7, 8, 1]],
    );
}

#[test]
fn subvector_dominance_reorders_only_within_the_same_front() {
    let goals: BTreeSet<_> = (0..3)
        .map(|source_block| BranchGoalId {
            function_id: 1,
            source_block,
            outcome: true,
        })
        .collect();
    let vectors: Vec<FitnessVector> = [[1, 3, 3], [3, 1, 1], [2, 2, 2], [4, 4, 4]]
        .into_iter()
        .map(|distances| {
            goals
                .iter()
                .copied()
                .zip(distances.map(|d| (0, d)))
                .collect()
        })
        .collect();
    let individuals: Vec<_> = vectors
        .iter()
        .enumerate()
        .map(|(index, fitness)| Individual {
            id: index as u64 + 1,
            statements: 2,
            fitness,
        })
        .collect();
    let mut fronts = vec![vec![1, 2, 3], vec![4]];
    sort_by_subvector_dominance(&mut fronts, &individuals, &goals);
    assert_eq!(fronts, [vec![2, 1, 3], vec![4]]);
}

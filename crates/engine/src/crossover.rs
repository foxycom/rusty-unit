use rusty_unit_core::test_case::TestCase;

use crate::Random;

const STATEMENT_LIMIT: usize = 256;

/// One attempted splice. The prefix must retain the primary call, independently
/// of what the donor contributes. Whole fragments remain options for short tests
/// with no useful internal cut.
pub(super) fn combine(
    parent: &TestCase,
    donor: &TestCase,
    target: &str,
    random: &mut Random,
    accept: impl Fn(&TestCase) -> bool,
) -> Option<TestCase> {
    let first_call = parent
        .statements
        .iter()
        .position(|statement| statement.call_path().as_deref() == Some(target))?;
    let prefix_end = if random.next() & 1 == 0 {
        parent.statements.len()
    } else {
        first_call + 1 + (random.next() % (parent.statements.len() - first_call) as u64) as usize
    };
    if donor.statements.is_empty() {
        return None;
    }
    let suffix_start = if random.next() & 1 == 0 {
        0
    } else {
        (random.next() % donor.statements.len() as u64) as usize
    };
    parent
        .crossover_at(prefix_end, donor, suffix_start, STATEMENT_LIMIT)
        .filter(accept)
}

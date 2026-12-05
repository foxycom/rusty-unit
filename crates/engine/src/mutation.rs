use rusty_unit_core::test_case::{Literal, Statement, TestCase};

use crate::Random;

/// Try at most one insertion and one deletion. Only a validated proposal
/// replaces the parent; regardless of the outcome the caller spends one slot.
pub fn change_structure(
    parent: &TestCase,
    fragment: &TestCase,
    random: &mut Random,
    accept: impl Fn(&TestCase) -> bool,
) -> Option<TestCase> {
    const GROWTH_LIMIT: usize = 256;
    let insert_first = random.next() & 1 == 0;
    for insert in [insert_first, !insert_first] {
        let proposal = if insert {
            let index = (random.next() % (parent.statements.len() as u64 + 1)) as usize;
            parent.insert_independent(index, fragment, GROWTH_LIMIT)
        } else {
            let index = (random.next() % parent.statements.len() as u64) as usize;
            parent.remove_with_dependents(index)
        };
        if let Some(proposal) = proposal.filter(&accept) {
            return Some(proposal);
        }
    }
    None
}

pub fn scalar_slots(program: &TestCase) -> Vec<i32> {
    program.statements.iter().filter_map(seed_slot).collect()
}

fn seed_slot(statement: &Statement) -> Option<i32> {
    match statement {
        Statement::Literal {
            value: Literal::I32(value),
            ..
        } => Some(*value),
        Statement::Literal {
            value: Literal::Bool(value),
            ..
        } => Some(i32::from(*value)),
        Statement::EnumVariant { variant, .. } => Some(*variant as i32),
        _ => None,
    }
}

/// Change one literal without changing its type or value ID. Return its
/// ordinal among literals and the new scalar seed slot used in run summaries.
pub fn change_scalar(program: &mut TestCase, random: &mut Random) -> Option<(usize, i32)> {
    let can_change = |statement: &Statement| match statement {
        Statement::Literal { .. } => true,
        Statement::EnumVariant { ty, .. } => ty.variants.len() > 1,
        _ => false,
    };
    let count = program
        .statements
        .iter()
        .filter(|statement| can_change(statement))
        .count();
    if count == 0 {
        return None;
    }
    let choice = (random.next() % count as u64) as usize;
    let (slot, statement) = program
        .statements
        .iter_mut()
        .filter(|statement| seed_slot(statement).is_some())
        .enumerate()
        .filter(|(_, statement)| can_change(statement))
        .nth(choice)
        .expect("counted mutable seed slot");
    match statement {
        Statement::Literal { value, .. } => {
            *value = match *value {
                Literal::Bool(value) => Literal::Bool(!value),
                Literal::I32(value) => {
                    let step = if random.next() & 1 == 0 { 1 } else { -1 };
                    Literal::I32(value.checked_add(step).unwrap_or_else(|| value - step))
                }
            }
        }
        Statement::EnumVariant { ty, variant, .. } => {
            let step = 1 + (random.next() % (ty.variants.len() as u64 - 1)) as usize;
            *variant = (*variant + step) % ty.variants.len();
        }
        _ => unreachable!("only mutable seed slots were selected"),
    }
    Some((slot, seed_slot(statement).expect("mutated seed slot")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusty_unit_core::test_case::ValueId;

    #[test]
    fn integer_mutation_never_wraps_or_stays_at_a_boundary() {
        let mut random = Random::new(0);
        for (start, expected) in [(i32::MIN, i32::MIN + 1), (i32::MAX, i32::MAX - 1)] {
            let mut program = TestCase::i32_call("target", &[start]).unwrap();
            let call = program.statements[1].clone();
            assert_eq!(
                change_scalar(&mut program, &mut random),
                Some((0, expected))
            );
            assert_eq!(
                program.statements[0],
                Statement::Literal {
                    result: ValueId(0),
                    value: Literal::I32(expected)
                }
            );
            assert_eq!(program.statements[1], call);
        }
    }

    #[test]
    fn boolean_mutation_flips_the_value_and_empty_programs_are_unchanged() {
        let mut random = Random::new(1);
        let mut program = TestCase::i32_call("no_inputs", &[]).unwrap();
        let original = program.clone();
        assert_eq!(change_scalar(&mut program, &mut random), None);
        assert_eq!(program, original);

        program.statements.insert(
            0,
            Statement::Literal {
                result: ValueId(3),
                value: Literal::Bool(false),
            },
        );
        assert_eq!(change_scalar(&mut program, &mut random), Some((0, 1)));
        assert_eq!(change_scalar(&mut program, &mut random), Some((0, 0)));
        assert_eq!(
            program.statements[0],
            Statement::Literal {
                result: ValueId(3),
                value: Literal::Bool(false)
            }
        );
    }
}

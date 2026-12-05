use std::collections::BTreeSet;

use rusty_unit_core::test_case::ValueType;

pub(super) struct ConstantSeeds {
    slots: Vec<usize>,
    values: Vec<i32>,
}

impl ConstantSeeds {
    pub(super) fn new(layout: &[ValueType], constants: impl Iterator<Item = i32>) -> Self {
        let slots = layout
            .iter()
            .enumerate()
            .filter_map(|(slot, ty)| (*ty == ValueType::I32).then_some(slot))
            .collect();
        let constants: BTreeSet<_> = constants.collect();
        let neighbors: BTreeSet<_> = constants
            .iter()
            .flat_map(|value| [value.checked_sub(1), value.checked_add(1)])
            .flatten()
            .collect();
        let values = constants
            .iter()
            .chain(neighbors.difference(&constants))
            .copied()
            .collect();
        Self { slots, values }
    }

    pub(super) fn apply(&self, visit: usize, arguments: &mut [i32]) {
        // Alternate seeded and unseeded visits. Each seeded visit changes just
        // one i32 slot; the rest retain the regular random draws.
        if visit % 2 != 0 || self.slots.is_empty() {
            return;
        }
        let trial = visit / 2;
        if let Some(&value) = self.values.get(trial / self.slots.len()) {
            arguments[self.slots[trial % self.slots.len()]] = value;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_rotate_over_i32_slots_without_wrapping_or_repeating_neighbors() {
        let seeds = ConstantSeeds::new(
            &[ValueType::Bool, ValueType::I32, ValueType::I32],
            [i32::MIN + 1, i32::MAX, i32::MIN, i32::MAX].into_iter(),
        );
        let original = [1, 23, 42];
        let values = [i32::MIN, i32::MIN + 1, i32::MAX, i32::MIN + 2, i32::MAX - 1];
        for (index, value) in values.into_iter().enumerate() {
            for slot in 0..2 {
                let mut arguments = original;
                let visit = index * 4 + slot * 2;
                seeds.apply(visit + 1, &mut arguments);
                assert_eq!(arguments, original);
                seeds.apply(visit, &mut arguments);
                let mut expected = original;
                expected[slot + 1] = value;
                assert_eq!(arguments, expected);
            }
        }
        let mut arguments = original;
        seeds.apply(20, &mut arguments);
        assert_eq!(arguments, original);
    }
}

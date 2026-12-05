use std::collections::BTreeSet;
use std::ops::Range;

use rusty_unit_core::associated::MethodSignatures;
use rusty_unit_core::test_case::{FactoryInput, Signature, Structs, ValueType};

use crate::{Random, scalar_layout};

pub(super) struct CallableSeed<'a> {
    pub(super) factory: FactoryInput<'a>,
    field_slots: Range<usize>,
    factory_inputs: &'a [ValueType],
}

impl<'a> CallableSeed<'a> {
    pub(super) fn plan(
        signature: &Signature,
        structs: &Structs,
        methods: &'a MethodSignatures,
    ) -> Option<Self> {
        let (parameter, key, path, method) =
            signature
                .parameters
                .iter()
                .enumerate()
                .find_map(|(index, ty)| {
                    let key = ty.owned_struct_key()?;
                    let (path, method) =
                        methods.iter().find(|(_, method)| method.constructs(ty))?;
                    Some((index, key, path, method))
                })?;
        let start = scalar_layout(&signature.parameters[..parameter], structs)?.len();
        let end = start + structs.get(key.as_ref())?.fields.len();
        Some(Self {
            factory: FactoryInput { parameter, path },
            field_slots: start..end,
            factory_inputs: &method.signature.parameters,
        })
    }

    pub(super) fn apply(&self, arguments: &mut Vec<i32>, random: &mut Random) {
        arguments.splice(
            self.field_slots.clone(),
            self.factory_inputs.iter().map(|ty| random.scalar(ty)),
        );
    }
}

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

use std::collections::BTreeSet;
use std::ops::Range;

use rusty_unit_core::associated::MethodSignatures;
use rusty_unit_core::test_case::{FactoryInput, ResultExpectation, Signature, Structs, ValueType};
use serde::{Deserialize, Serialize};

use crate::{Random, scalar_layout};

/// One pass through a callable's unit-enum slot, including explicitly checked inputs.
pub(super) struct EnumPass {
    slot: usize,
    remaining: Vec<i32>,
}

impl EnumPass {
    pub(super) fn new(layout: &[ValueType]) -> Option<Self> {
        layout.iter().enumerate().find_map(|(slot, ty)| {
            let ValueType::UnitEnum(ty) = ty else {
                return None;
            };
            Some(Self {
                slot,
                remaining: (0..ty.variants.len() as i32).collect(),
            })
        })
    }

    pub(super) fn has_remaining(&self) -> bool {
        !self.remaining.is_empty()
    }

    pub(super) fn record(&mut self, arguments: &[i32]) {
        self.remaining
            .retain(|&variant| variant != arguments[self.slot]);
    }

    pub(super) fn apply(&mut self, arguments: &mut [i32]) {
        if self.has_remaining() {
            // Reuse the ordinary enum draw; don't shift any other RNG draws.
            let index = arguments[self.slot] as usize % self.remaining.len();
            arguments[self.slot] = self.remaining.swap_remove(index);
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
pub(super) enum ParserInput {
    Plain(String),
    Checked(CheckedInput),
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CheckedInput {
    input: String,
    expect: ParserExpectation,
}

#[derive(Deserialize, Serialize)]
#[serde(untagged, deny_unknown_fields)]
pub(super) enum ParserExpectation {
    Result(ResultExpectation),
    Text { text: String },
    RoundTrip { round_trip: String },
}

impl ParserInput {
    pub(super) fn is_checked(&self) -> bool {
        matches!(self, Self::Checked(_))
    }

    pub(super) fn expects_duration(&self) -> bool {
        matches!(
            self,
            Self::Checked(CheckedInput {
                expect: ParserExpectation::Result(ResultExpectation::Duration { .. }),
                ..
            })
        )
    }

    pub(super) fn expects_text(&self) -> bool {
        matches!(
            self,
            Self::Checked(CheckedInput {
                expect: ParserExpectation::Text { .. },
                ..
            })
        )
    }

    pub(super) fn round_trip_decoder(&self) -> Option<&str> {
        match self {
            Self::Checked(CheckedInput {
                expect: ParserExpectation::RoundTrip { round_trip },
                ..
            }) => Some(round_trip),
            _ => None,
        }
    }

    fn case(&self) -> (&str, Option<&ParserExpectation>) {
        match self {
            Self::Plain(input) => (input, None),
            Self::Checked(case) => (&case.input, Some(&case.expect)),
        }
    }
}

/// Run configured checks once, before sampling additional strings.
pub(super) fn parser_input(
    inputs: Option<&[ParserInput]>,
    seed: u64,
    visit: usize,
) -> (&str, Option<&ParserExpectation>) {
    const CORPUS: &[&str] = &[
        "",
        " ",
        "0",
        "0s",
        "1ns",
        "999ms",
        "1s",
        "1h 30m",
        "2 days",
        "2w",
        "1month",
        "1h30m",
        "1.5s",
        "-1s",
        "1x",
        "999999999999999999999999s",
        "1970-01-01T00:00:00Z",
        "2000-02-29T12:34:56.123Z",
        "2024-01-01 12:34:56",
        "2024-01-01T00:00:00+00:00",
        "1900-02-29T00:00:00Z",
        "9999-12-31T23:59:59Z",
        "2024-13-01T00:00:00Z",
        "2024-01-01T24:00:00Z",
        "text",
        "é",
        "1µs",
        "\"quoted\"",
        "line\nbreak",
        "\0",
    ];
    let inputs = inputs.unwrap_or_default();
    let (checked, plain) = inputs.split_at(inputs.partition_point(ParserInput::is_checked));
    if let Some(case) = checked.get(visit) {
        return case.case();
    }
    let index = |len| ((seed % len as u64) as usize + visit - checked.len()) % len;
    if plain.is_empty() {
        (CORPUS[index(CORPUS.len())], None)
    } else {
        plain[index(plain.len())].case()
    }
}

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

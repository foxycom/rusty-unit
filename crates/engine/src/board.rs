use rusty_unit_core::test_case::{BoardStep, ValueId};
use serde::{Deserialize, Serialize};

use crate::{Random, Result};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BoardPlan {
    pub constructor: String,
    pub put: String,
    pub get: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_player: Option<String>,
    expect: Occupancy,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Occupancy {
    untouched_occupied: bool,
    played_occupied: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    turn_cycle: Option<TurnCycle>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct TurnCycle {
    different_players: bool,
    next_after_two: Turn,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Turn {
    First,
    Second,
}

impl BoardPlan {
    pub fn generate(&self, seed: u64, samples: usize) -> Result<Vec<Vec<BoardStep>>> {
        let mut cells: Vec<_> = (0..3)
            .flat_map(|row| (0..3).map(move |column| (row, column)))
            .collect();
        let mut order = [0, 1, 2];
        if self.next_player.is_some() != self.expect.turn_cycle.is_some() {
            return Err(
                "next_player and explicit turn_cycle expectations must be supplied together".into(),
            );
        }
        let max_samples = if self.next_player.is_some() {
            if !self.expect.played_occupied {
                return Err("player identity checks require an occupied field after a move".into());
            }
            cells.len() * (cells.len() - 1)
        } else {
            cells.len() * order.len()
        };
        if samples > max_samples {
            return Err(format!(
                "board sequence budget cannot exceed the {max_samples} distinct scenarios"
            ));
        }
        let mut rng = Random::new(seed);
        for index in (1..cells.len()).rev() {
            cells.swap(index, (rng.next() % (index as u64 + 1)) as usize);
        }
        if let Some(cycle) = &self.expect.turn_cycle {
            return Ok((0..samples)
                .map(|visit| {
                    let first = visit % cells.len();
                    let second = (first + 1 + visit / cells.len()) % cells.len();
                    self.two_moves(cells[first], cells[second], cycle)
                })
                .collect());
        }
        order.rotate_left((rng.next() % 3) as usize);
        Ok((0..samples)
            .map(|visit| {
                let (row, column) = cells[visit % cells.len()];
                let (other_row, other_column) = cells[(visit + 1) % cells.len()];
                let before = BoardStep::Read {
                    row,
                    column,
                    occupied: self.expect.untouched_occupied,
                };
                let write = BoardStep::Put { row, column };
                let after = BoardStep::Read {
                    row,
                    column,
                    occupied: self.expect.played_occupied,
                };
                let other = BoardStep::Read {
                    row: other_row,
                    column: other_column,
                    occupied: self.expect.untouched_occupied,
                };
                // Interleave orders across positions; each block of nine treats a
                // given position differently from the preceding block.
                match order[(visit + visit / cells.len()) % order.len()] {
                    0 => vec![before, write, after],
                    1 => vec![before, other, write, after],
                    _ => vec![before, write, after, other],
                }
            })
            .collect())
    }

    pub fn call_sequence(&self, steps: &[BoardStep]) -> Vec<String> {
        std::iter::once(self.constructor.clone())
            .chain(steps.iter().filter_map(|step| match step {
                BoardStep::Put { .. } => Some(self.put.clone()),
                BoardStep::Read { .. } | BoardStep::ReadPlayer { .. } => Some(self.get.clone()),
                BoardStep::CapturePlayer { .. } | BoardStep::CheckTurn { .. } => {
                    self.next_player.clone()
                }
                BoardStep::CheckPlayers { .. } => None,
            }))
            .collect()
    }

    fn two_moves(&self, a: (u8, u8), b: (u8, u8), cycle: &TurnCycle) -> Vec<BoardStep> {
        let first = ValueId(0);
        let second = ValueId(1);
        let untouched = |(row, column)| BoardStep::Read {
            row,
            column,
            occupied: self.expect.untouched_occupied,
        };
        let put = |(row, column)| BoardStep::Put { row, column };
        let played = |(row, column), player| BoardStep::ReadPlayer {
            row,
            column,
            player,
        };
        vec![
            untouched(a),
            BoardStep::CapturePlayer { bind: first },
            put(a),
            played(a, first),
            untouched(b),
            BoardStep::CapturePlayer { bind: second },
            BoardStep::CheckPlayers {
                first,
                second,
                different: cycle.different_players,
            },
            put(b),
            played(a, first),
            played(b, second),
            BoardStep::CheckTurn {
                player: match cycle.next_after_two {
                    Turn::First => first,
                    Turn::Second => second,
                },
            },
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn two_move_sampling_visits_each_ordered_pair_once_at_a_fixed_seed() {
        let plan: BoardPlan =
            serde_json::from_str(include_str!("../../../experiments/gamie-turn-cycle.json"))
                .unwrap();
        let cases = plan.generate(42, 72).unwrap();
        assert_eq!(cases, plan.generate(42, 72).unwrap());
        assert_ne!(cases, plan.generate(7, 72).unwrap());
        let pairs = cases
            .iter()
            .map(|steps| {
                let moves: Vec<_> = steps
                    .iter()
                    .filter_map(|step| match *step {
                        BoardStep::Put { row, column } => Some((row, column)),
                        _ => None,
                    })
                    .collect();
                assert_ne!(moves[0], moves[1]);
                assert_eq!(
                    steps.last(),
                    Some(&BoardStep::CheckTurn { player: ValueId(0) })
                );
                moves
            })
            .collect::<BTreeSet<_>>();
        assert_eq!(pairs.len(), 72);
        assert!(plan.generate(42, 73).is_err());
    }
}

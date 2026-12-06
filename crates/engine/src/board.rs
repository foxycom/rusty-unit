use rusty_unit_core::test_case::BoardStep;
use serde::{Deserialize, Serialize};

use crate::{Random, Result};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BoardPlan {
    pub constructor: String,
    pub put: String,
    pub get: String,
    expect: Occupancy,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Occupancy {
    untouched_occupied: bool,
    played_occupied: bool,
}

impl BoardPlan {
    pub fn generate(&self, seed: u64, samples: usize) -> Result<Vec<Vec<BoardStep>>> {
        let mut cells: Vec<_> = (0..3)
            .flat_map(|row| (0..3).map(move |column| (row, column)))
            .collect();
        let mut order = [0, 1, 2];
        if samples > cells.len() * order.len() {
            return Err("board sequence budget cannot exceed the 27 distinct scenarios".into());
        }
        let mut rng = Random::new(seed);
        for index in (1..cells.len()).rev() {
            cells.swap(index, (rng.next() % (index as u64 + 1)) as usize);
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
            .chain(steps.iter().map(|step| match step {
                BoardStep::Put { .. } => self.put.clone(),
                BoardStep::Read { .. } => self.get.clone(),
            }))
            .collect()
    }
}

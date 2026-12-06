//! Small file-backed monitor for instrumentation smoke tests. This is separate
//! from the legacy Redis runtime and is not an experiment-storage migration.

// Unit-test harnesses link std even when the library itself is no_std.
extern crate std;

use std::cell::Cell;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::sync::{Mutex, OnceLock};

#[path = "branch_distance.rs"]
mod branch_distance;
use branch_distance::{Distances, Operator, int_distances};

std::thread_local! { static TEST_ID: Cell<u64> = const { Cell::new(0) }; }
static TRACE: OnceLock<Mutex<Option<File>>> = OnceLock::new();

pub fn set_test_id(id: u64) {
    let _ = TEST_ID.try_with(|value| value.set(id));
}

// No unwrap, panicking IO, or code under test is called from this monitor.
// An unavailable trace file is reported; the original function keeps running.
pub fn trace_block(function: u64, block: u64) {
    write_event(None, format_args!("{function} {block}"));
}

pub fn trace_match_arm(function: u64, source: u64, target: u64, actual: i32, arm: i32) {
    let distance = actual.abs_diff(arm);
    write_event(
        Some("match"),
        format_args!("{function} {source} {target} {distance}"),
    );
}

pub fn trace_branch_int(
    function: u64,
    source: u64,
    when_true: u64,
    when_false: u64,
    left: i128,
    right: i128,
    operator: u64,
    negated: bool,
    actual: bool,
) {
    let distances = Operator::from_code(operator)
        .map(|op| int_distances(op, left, right, negated, actual))
        .unwrap_or_else(|| Distances::boolean(actual));
    trace_branch(function, source, when_true, when_false, distances);
}

pub fn trace_branch_bool(
    function: u64,
    source: u64,
    when_true: u64,
    when_false: u64,
    actual: bool,
) {
    trace_branch(
        function,
        source,
        when_true,
        when_false,
        Distances::boolean(actual),
    );
}

fn trace_branch(function: u64, source: u64, when_true: u64, when_false: u64, distances: Distances) {
    write_event(
        Some("branch"),
        format_args!(
            "{function} {source} {when_true} {when_false} {} {} {}",
            distances.when_true,
            distances.when_false,
            u8::from(distances.precise)
        ),
    );
}

fn write_event(kind: Option<&str>, event: std::fmt::Arguments<'_>) {
    let trace = TRACE.get_or_init(|| {
        let file = std::env::var_os("RU_TRACE_FILE")
            .and_then(|path| OpenOptions::new().create(true).append(true).open(path).ok());
        if file.is_none() {
            let _ = writeln!(
                io::stderr().lock(),
                "rusty_monitor: cannot open RU_TRACE_FILE"
            );
        }
        Mutex::new(file)
    });
    if let Ok(mut trace) = trace.lock() {
        if let Some(file) = trace.as_mut() {
            let id = TEST_ID.try_with(Cell::get).unwrap_or(0);
            let result = match kind {
                Some(kind) => writeln!(file, "{kind} {id} {event}"),
                None => writeln!(file, "{id} {event}"),
            };
            if let Err(error) = result {
                let _ = writeln!(
                    io::stderr().lock(),
                    "rusty_monitor: cannot write trace: {error}"
                );
            }
        }
    }
}

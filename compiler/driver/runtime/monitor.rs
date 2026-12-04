//! Small file-backed monitor for instrumentation smoke tests. This is separate
//! from the legacy Redis runtime and is not an experiment-storage migration.

use std::cell::Cell;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::sync::{Mutex, OnceLock};

thread_local! { static TEST_ID: Cell<u64> = const { Cell::new(0) }; }
static TRACE: OnceLock<Mutex<Option<File>>> = OnceLock::new();

pub fn set_test_id(id: u64) {
    let _ = TEST_ID.try_with(|value| value.set(id));
}

// No unwrap, panicking IO, or code under test is called from this monitor.
// An unavailable trace file is reported; the original function keeps running.
pub fn trace_block(function: u64, block: u64) {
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
            if let Err(error) = writeln!(file, "{id} {function} {block}") {
                let _ = writeln!(
                    io::stderr().lock(),
                    "rusty_monitor: cannot write trace: {error}"
                );
            }
        }
    }
}

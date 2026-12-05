use std::cell::Cell;

thread_local! {
    static PREVIOUS: Cell<Option<i32>> = const { Cell::new(None) };
}

pub fn record(input: i32) -> bool {
    if input == -123_456_789 {
        std::hint::black_box(());
    }
    let previous = PREVIOUS.with(|cell| cell.replace(Some(input)));
    if previous.is_some_and(|value| value != input) {
        std::hint::black_box(true)
    } else {
        std::hint::black_box(false)
    }
}

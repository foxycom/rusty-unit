#![allow(dead_code)]

pub fn branch(value: i32) -> i32 {
    if value < 0 {
        -1
    } else if value == 0 {
        0
    } else {
        1
    }
}

pub fn choose(value: u8) -> i32 {
    match value {
        0 => 10,
        1 | 2 => 20,
        _ => 30,
    }
}

pub fn loop_sum(mut value: u32) -> u32 {
    let mut total = 0;
    while value > 0 {
        total += value;
        value -= 1;
    }
    total
}

pub fn divide(left: i32, right: i32) -> i32 {
    left / right
}

struct Guard;

impl Drop for Guard {
    fn drop(&mut self) {
        std::hint::black_box(0);
    }
}

pub fn cleanup(value: i32) -> i32 {
    let _guard = Guard;
    if value == 0 {
        panic!("expected fixture panic");
    }
    value
}

pub fn forever() -> i32 {
    loop {
        std::hint::spin_loop();
    }
}

pub fn partial(flag: bool) -> i32 {
    if flag {
        loop {
            std::hint::spin_loop();
        }
    } else {
        1
    }
}

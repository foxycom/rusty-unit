#![allow(dead_code)]

pub fn lt(x: i32) -> i32 {
    if x < 10 { 1 } else { 0 }
}
pub fn le(x: i32) -> i32 {
    if x <= 10 { 1 } else { 0 }
}
pub fn eq(x: i32) -> i32 {
    if x == 10 { 1 } else { 0 }
}
pub fn ne(x: i32) -> i32 {
    if x != 10 { 1 } else { 0 }
}
pub fn gt(x: i32) -> i32 {
    if x > 10 { 1 } else { 0 }
}
pub fn ge(x: i32) -> i32 {
    if x >= 10 { 1 } else { 0 }
}
pub fn pair(x: i32, y: i32) -> i32 {
    if x < y { 1 } else { 0 }
}
pub fn negated(x: i32) -> i32 {
    if !(x < 10) { 1 } else { 0 }
}
pub fn fallback(x: i64) -> i32 {
    if x < 10 { 1 } else { 0 }
}
pub fn unsigned(x: u32) -> i32 {
    if x < 10 { 1 } else { 0 }
}
pub fn cross_block(x: i32, y: i32) -> i32 {
    let condition = x < 10;
    if y > 0 {
        if condition { 1 } else { 0 }
    } else {
        -1
    }
}
pub fn snapshot(mut x: i32) -> i32 {
    let condition = x < 10;
    x = 1000;
    if condition { x } else { -x }
}
pub fn nested(x: i32, y: i32) -> i32 {
    if x < 10 {
        if y == 5 {
            std::hint::black_box(1)
        } else {
            std::hint::black_box(2)
        }
    } else {
        std::hint::black_box(3)
    }
}

pub fn integer_match(x: i32) -> i32 {
    match x {
        i32::MIN => std::hint::black_box(1),
        -10 => std::hint::black_box(2),
        5 => std::hint::black_box(3),
        20 | 21 => std::hint::black_box(4),
        _ => std::hint::black_box(5),
    }
}

pub fn unsigned_match(x: u32) -> i32 {
    match x {
        1 => std::hint::black_box(1),
        5 => std::hint::black_box(2),
        _ => std::hint::black_box(3),
    }
}

pub fn rare_value(input: i32) -> i32 {
    if input == -123_456_789 {
        std::hint::black_box(1)
    } else {
        std::hint::black_box(0)
    }
}

pub fn without_comparison(input: i32) -> i32 {
    input.rotate_left(4)
}

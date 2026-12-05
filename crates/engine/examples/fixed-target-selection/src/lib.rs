pub fn nested(input: i32) -> i32 {
    if input < 10 {
        if input.wrapping_add(3) == 10 {
            std::hint::black_box(1)
        } else {
            std::hint::black_box(2)
        }
    } else {
        std::hint::black_box(3)
    }
}

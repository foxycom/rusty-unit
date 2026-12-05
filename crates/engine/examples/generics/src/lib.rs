pub trait Measure {
    fn value(self) -> i32;
}

impl Measure for i32 {
    fn value(self) -> i32 {
        self
    }
}

pub fn measure<T: Measure>(value: T) -> i32 {
    let value = value.value();
    if value < 0 {
        -1
    } else if value == 0 {
        0
    } else {
        1
    }
}

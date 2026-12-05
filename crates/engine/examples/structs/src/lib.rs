pub struct Point {
    pub x: i32,
    pub active: bool,
}

pub fn inspect(point: Point) -> i32 {
    if !point.active {
        0
    } else if point.x < 0 {
        -1
    } else {
        1
    }
}

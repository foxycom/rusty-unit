#![allow(dead_code)]

pub mod nested;

pub struct Point {
    pub x: i32,
    pub y: i32,
}

pub struct Secret {
    pub count: u32,
    enabled: bool,
}

pub fn add(left: i32, right: i32) -> i32 {
    left + right
}

pub fn make(x: i32, y: i32) -> Point {
    Point { x, y }
}

pub fn mutate(point: &mut Point, marker: &str) -> bool {
    point.x += 1;
    !marker.is_empty()
}

fn no_return() {
    fn nested_inside_function() {}
    nested_inside_function();
}

pub struct Generic<T> {
    pub value: T,
}

pub struct Tuple(pub i32);
pub struct Unit;

pub fn generic<T>(value: T) -> T {
    value
}

pub unsafe fn unsafe_function(value: i32) -> i32 {
    value
}

pub async fn async_function() -> i32 {
    1
}

pub fn array(value: [u8; 2]) -> [u8; 2] {
    value
}

pub fn external(value: String) -> String {
    value
}

pub extern "C" fn foreign_abi(value: i32) -> i32 {
    value
}

impl Point {
    pub fn associated() -> Self {
        Self { x: 0, y: 0 }
    }
}

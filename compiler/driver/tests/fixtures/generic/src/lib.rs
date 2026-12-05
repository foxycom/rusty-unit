pub trait Measure {
    fn value(self) -> i32;
}

impl Measure for i32 {
    fn value(self) -> i32 {
        self
    }
}

pub fn measure<T: Measure>(value: T) -> i32 {
    value.value()
}

pub fn unconstrained<T>(value: T) -> T {
    value
}

pub trait BoolOnly {}
impl BoolOnly for bool {}

pub fn bool_only<T: BoolOnly>(value: T) -> T {
    value
}

pub trait NotAvailable {}

pub fn unavailable<T: NotAvailable>(value: T) -> T {
    value
}

pub fn two<T, U>(a: T, b: U) -> (T, U) {
    (a, b)
}

pub fn lifetime_bound<T: Measure + 'static>(value: T) -> i32 {
    value.value()
}

pub fn projected<T: Iterator>(mut value: T) -> Option<T::Item> {
    value.next()
}

pub fn ordinary(value: i32) -> i32 {
    value
}

pub struct Packet<T> {
    pub payload: T,
    pub enabled: bool,
}

pub struct Restricted<T: Measure> {
    pub payload: T,
}

pub struct Hidden<T> {
    payload: T,
}

pub struct Nested<T> {
    pub payload: Packet<T>,
}

pub fn consume_i32(packet: Packet<i32>) -> i32 {
    packet.payload
}

pub fn consume_bool(packet: Packet<bool>) -> bool {
    packet.payload && packet.enabled
}

pub fn consume_restricted(packet: Restricted<i32>) -> i32 {
    packet.payload
}

pub fn consume_hidden(packet: Hidden<i32>) -> i32 {
    packet.payload
}

pub fn consume_wide(packet: Packet<u32>) -> u32 {
    packet.payload
}

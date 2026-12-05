pub struct Packet<T> {
    pub payload: T,
    pub enabled: bool,
}

pub fn consume_i32(packet: Packet<i32>) -> i32 {
    if packet.enabled { packet.payload } else { 0 }
}

pub fn consume_bool(packet: Packet<bool>) -> bool {
    packet.enabled && packet.payload
}

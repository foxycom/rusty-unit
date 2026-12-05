pub struct Sample {
    pub value: i32,
    pub enabled: bool,
}

impl Sample {
    pub fn from_flag(enabled: bool) -> Self {
        Self {
            value: 123_456_789,
            enabled,
        }
    }

    pub fn as_number(&self) -> i32 {
        self.value
    }
}

pub fn consume_sample(before: i32, sample: Sample, after: i32) -> i32 {
    if sample.value == 123_456_789 {
        std::hint::black_box(before)
    } else {
        std::hint::black_box(after)
    }
}

pub struct Packet<T> {
    pub payload: T,
    pub marker: i32,
}

impl<T: Default> Packet<T> {
    pub fn create() -> Self {
        Self {
            payload: T::default(),
            marker: -123_456_789,
        }
    }
}

pub fn consume_i32(packet: Packet<i32>) -> i32 {
    if packet.marker == -123_456_789 {
        std::hint::black_box(1)
    } else {
        std::hint::black_box(packet.payload)
    }
}

pub fn consume_bool(packet: Packet<bool>) -> bool {
    packet.payload
}

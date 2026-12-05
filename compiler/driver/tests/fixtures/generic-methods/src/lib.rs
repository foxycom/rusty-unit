pub trait Measure {
    type Reading;
    type Unsupported;

    fn reading(&self) -> Self::Reading;
    fn unsupported(&self) -> Self::Unsupported;
}

impl Measure for i32 {
    type Reading = i32;
    type Unsupported = [i32; 1];

    fn reading(&self) -> i32 {
        *self
    }

    fn unsupported(&self) -> [i32; 1] {
        [*self]
    }
}

pub trait Missing {}

pub struct Packet<T> {
    pub value: T,
}

impl<T: Measure> Packet<T> {
    pub fn new(value: T) -> Self {
        Self { value }
    }

    pub fn read(&self) -> <T as Measure>::Reading {
        self.value.reading()
    }

    pub fn update(&mut self, value: T) {
        self.value = value;
    }

    pub fn projected_array(&self) -> T::Unsupported {
        self.value.unsupported()
    }

    pub fn has_extra_bound(&self) where T: Missing {}

    pub fn explicit_lifetime<'a>(&'a self) {}
}

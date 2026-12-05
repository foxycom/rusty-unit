pub trait Measure: Copy {
    type Reading;

    fn reading(self) -> Self::Reading;
    fn changed_value(self, input: Self) -> Self;
    fn assert_changed(self, initial: Self);
}

impl Measure for i32 {
    type Reading = i32;

    fn reading(self) -> Self::Reading {
        self
    }

    fn changed_value(self, input: Self) -> Self {
        if self == input { !input } else { input }
    }

    fn assert_changed(self, initial: Self) {
        assert_ne!(self, initial);
    }
}

pub struct Packet<T> {
    pub value: T,
    pub initial: T,
    pub updated: bool,
}

impl<T: Measure> Packet<T> {
    pub fn new(value: T) -> Self {
        Self {
            value,
            initial: value,
            updated: false,
        }
    }

    pub fn read(&self) -> <T as Measure>::Reading {
        if self.updated {
            self.value.assert_changed(self.initial);
        }
        self.value.reading()
    }

    pub fn update(&mut self, input: T) {
        self.value = self.initial.changed_value(input);
        self.updated = true;
    }

    pub fn finish(self) -> <T as Measure>::Reading {
        assert!(self.updated);
        self.value.reading()
    }
}

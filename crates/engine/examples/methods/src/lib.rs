pub struct Point {
    pub x: i32,
    pub initial: i32,
    pub expected: i32,
    pub updated: bool,
}

impl Point {
    pub fn new(x: i32) -> Self {
        Self {
            x,
            initial: x,
            expected: x,
            updated: false,
        }
    }

    pub fn read(&self) -> i32 {
        if self.updated {
            // Fixture oracle: the generated read after update observes a change.
            assert_ne!(self.x, self.initial);
            assert_eq!(self.x, self.expected);
        } else {
            assert_eq!(self.x, self.initial);
        }
        self.x
    }

    pub fn update(&mut self, x: i32) {
        // Guarantee a state change even when both sampled inputs are equal.
        self.expected = if x == self.initial { !x } else { x };
        self.x = self.expected;
        self.updated = true;
    }

    pub fn finish(self) -> i32 {
        assert!(self.updated);
        self.x
    }
}

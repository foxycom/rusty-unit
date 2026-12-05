pub struct Point {
    pub x: i32,
    pub initial: i32,
    pub updated: bool,
}

impl Point {
    pub fn new(x: i32) -> Self {
        Self {
            x,
            initial: x,
            updated: false,
        }
    }

    pub fn compare(&self, other: &Self) -> bool {
        if self.updated {
            // Fixture oracle: the final comparison sees changes through both borrows.
            assert_ne!(self.x, self.initial);
            assert!(other.updated);
            assert_eq!(self.x, other.x);
        } else {
            assert!(!other.updated);
            assert_eq!(other.x, other.initial);
        }
        self.x == other.x
    }

    pub fn update_from(&mut self, other: &mut Self) {
        let x = if self.initial == other.x {
            !other.x
        } else {
            other.x
        };
        self.x = x;
        other.x = x;
        self.updated = true;
        other.updated = true;
    }

    pub fn finish(self) -> i32 {
        assert!(self.updated);
        self.x
    }
}

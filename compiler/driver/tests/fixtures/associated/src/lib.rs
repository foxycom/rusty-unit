pub struct Point {
    pub x: i32,
}

impl Point {
    pub fn new(x: i32) -> Self {
        Self { x }
    }

    pub fn read(&self) -> i32 {
        self.x
    }

    pub fn update(&mut self, x: i32) {
        self.x = x;
    }

    pub fn finish(self) -> i32 {
        self.x
    }

    fn private(&self) {}

    pub fn escapes(&self) -> &i32 {
        &self.x
    }

    pub fn compare(&self, other: &Self) -> bool {
        self.x == other.x
    }

    pub fn copy_from(&mut self, other: &mut Self) {
        self.x = other.x;
    }

    pub fn takes_ref(x: &i32) -> i32 {
        *x
    }

    pub fn static_argument(_: &'static Self) {}

    pub fn static_receiver(&'static self) {
        let _ = self;
    }

    pub fn boxed(self: Box<Self>) -> i32 {
        self.x
    }

    pub fn generic<T>(&self, _: T) {}
    pub unsafe fn unsafe_method(&self) {}
    pub async fn async_method(&self) {}
}

pub trait Ignored {
    fn trait_method(&self);
}

impl Ignored for Point {
    fn trait_method(&self) {}
}

pub struct Generic<T, U> {
    pub value: T,
    pub other: U,
}

impl<T, U> Generic<T, U> {
    pub fn generic_impl(&self) {}
}

pub struct Hidden {
    x: i32,
}

impl Hidden {
    pub fn hidden_field(&self) -> i32 {
        self.x
    }
}

mod nested {
    impl super::Point {
        pub fn out_of_scope(&self) {}
    }
}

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

    pub fn takes_ref(x: &Point) -> i32 {
        x.x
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

pub struct Generic<T> {
    pub value: T,
}

impl<T> Generic<T> {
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

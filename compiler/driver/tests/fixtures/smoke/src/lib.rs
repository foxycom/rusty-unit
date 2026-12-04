#[cfg(intentional_error)]
compile_error!("intentional driver smoke-test error");

pub fn classify(value: i32) -> &'static str {
    if value < 0 {
        "negative"
    } else if value == 0 {
        "zero"
    } else {
        "positive"
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn classifies_all_branches() {
        assert_eq!(super::classify(-1), "negative");
        assert_eq!(super::classify(0), "zero");
        assert_eq!(super::classify(1), "positive");
    }

    #[test]
    fn receives_cargo_rustflags() {
        assert!(cfg!(wrapper_smoke), "Cargo must forward RUSTFLAGS");
    }
}

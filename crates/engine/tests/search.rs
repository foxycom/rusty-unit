use rusty_unit_engine::{Config, search};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fixture(PathBuf);
impl Fixture {
    fn new(source: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let parent = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../compiler/driver/target/engine-tests");
        fs::create_dir_all(&parent).unwrap();
        let root = parent.join(format!(
            "run with spaces-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("input")).unwrap();
        fs::create_dir(root.join("input/src")).unwrap();
        fs::write(root.join("input/Cargo.toml"), "[package]\nname=\"engine-fixture\"\nversion=\"0.0.0\"\nedition=\"2024\"\n[workspace]\n").unwrap();
        fs::write(root.join("input/src/lib.rs"), source).unwrap();
        Self(root)
    }
    fn config(&self, name: &str) -> Config {
        Config {
            input: self.0.join("input"),
            output: self.0.join(name),
            driver: PathBuf::from(env!("CARGO_BIN_EXE_rusty-unit"))
                .with_file_name("rusty-unit-driver"),
            seed: 42,
            samples: 64,
            timeout_seconds: 30,
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn real_search_is_reproducible_preserves_sources_and_rejects_panicking_tests() {
    let source = "pub fn classify(x:i32)->i32 { if x<0 {-1} else if x==0 {0} else {1} }\nfn may_panic(x:i32)->i32 { if x==0 {panic!(\"fixture panic\")} x }";
    let fixture = Fixture::new(source);
    let first = search(fixture.config("first")).unwrap();
    let second = search(fixture.config("second")).unwrap();
    assert_eq!(first.candidates, second.candidates);
    assert_eq!(first.archive, second.archive);
    assert_eq!(first.covered_blocks, second.covered_blocks);
    assert!(first.passed > 0 && first.failed > 0);
    assert!(!first.archive.is_empty() && first.archive.len() < first.candidates.len());
    assert!(first.covered_blocks <= first.total_blocks);
    assert!(
        !first
            .archive
            .iter()
            .any(|c| c.function == "may_panic" && c.arguments == [0])
    );
    assert_eq!(
        fs::read_to_string(fixture.0.join("input/src/lib.rs")).unwrap(),
        source
    );
    assert!(!fixture.0.join("input/target").exists());
    assert!(fixture.0.join("first/summary.json").is_file());
    assert!(!fixture.0.join("first/crate/src/rusty_monitor.rs").exists());
    assert!(
        search(fixture.config("first"))
            .unwrap_err()
            .contains("new directory")
    );
}

#[test]
fn unsupported_signatures_are_explicit_and_never_execute() {
    let fixture = Fixture::new("pub fn unsupported(x:&str)->bool { !x.is_empty() }");
    let error = search(fixture.config("unsupported")).err().unwrap();
    assert!(error.contains("no supported"), "{error}");
    assert!(!fixture.0.join("unsupported/execution.stdout").exists());
}

#[test]
fn timeout_stops_the_generated_test_process_group() {
    let fixture = Fixture::new(
        "pub fn slow(x:i32)->i32 { std::thread::sleep(std::time::Duration::from_secs(30)); x }",
    );
    let mut config = fixture.config("slow");
    config.samples = 1;
    config.timeout_seconds = 2;
    let started = std::time::Instant::now();
    let error = search(config).err().unwrap();
    assert!(error.contains("timeout"), "{error}");
    assert!(started.elapsed().as_secs() < 15);
}

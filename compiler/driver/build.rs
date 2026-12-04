use std::env;
use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=rust-toolchain.toml");
    println!("cargo:rerun-if-changed=../../rust-toolchain.toml");
    println!("cargo:rerun-if-env-changed=RUSTC");

    let rustc = env::var_os("RUSTC").expect("Cargo must provide RUSTC");
    let output = Command::new(&rustc)
        .arg("--print=sysroot")
        .output()
        .expect("could not query the build compiler's sysroot");
    assert!(output.status.success(), "could not determine the sysroot");
    let sysroot = String::from_utf8(output.stdout).expect("sysroot is not UTF-8");
    let sysroot = sysroot.trim();

    println!("cargo:rustc-env=RUSTY_UNIT_SYSROOT={sysroot}");
    println!(
        "cargo:rustc-env=RUSTY_UNIT_RUSTC={}",
        Path::new(&rustc).display()
    );

    let version = Command::new(&rustc)
        .arg("--version")
        .output()
        .expect("could not query rustc version");
    assert!(version.status.success());
    println!(
        "cargo:rustc-env=RUSTY_UNIT_RUSTC_VERSION={}",
        String::from_utf8(version.stdout).unwrap().trim()
    );

    // Let the binary find librustc_driver even outside `cargo run`. The driver
    // remains tied to the exact toolchain used to build it.
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    if target_os == "macos" || target_os == "linux" {
        let lib = Path::new(sysroot).join("lib");
        println!("cargo:rustc-link-arg=-Wl,-rpath,{}", lib.display());
    }
}

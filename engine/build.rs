use std::env;
use std::fs;
use std::path::Path;

// Copies the recorded tape into OUT_DIR so main.rs can include_str! it.
// That is what makes the finished executable self-contained: the program
// travels inside the binary, and no side-car .txt file is needed.
//
// If TAPEHOLDER_TAPE points at a tape file, that file is embedded.
// Otherwise the engine falls back to reading the tape from argv[1].
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=TAPEHOLDER_TAPE");

    let manifest = env::var("CARGO_MANIFEST_DIR").expect("no CARGO_MANIFEST_DIR");
    let out = Path::new(&env::var("OUT_DIR").expect("no OUT_DIR")).join("tape.txt");

    let src = env::var("TAPEHOLDER_TAPE")
        .ok()
        .map(|s| Path::new(&s).to_path_buf())
        .filter(|p| p.exists())
        .unwrap_or_else(|| Path::new(&manifest).join("tape_embedded.txt"));

    if src.exists() {
        fs::copy(&src, &out).expect("failed to copy tape into OUT_DIR");
        println!("cargo:rerun-if-changed={}", src.display());
    } else {
        fs::write(&out, b"").expect("failed to write empty tape");
        println!(
            "cargo:warning=no tape found; the engine will need a tape path as its first argument"
        );
    }
}

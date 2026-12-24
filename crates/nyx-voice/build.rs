//! Compiles the Objective-C part: Rust cannot catch an Objective-C exception.

fn main() {
    println!("cargo:rerun-if-changed=src/engine.m");
    cc::Build::new()
        .file("src/engine.m")
        .flag("-fobjc-exceptions")
        // As Rust's own code is built, and not for the macOS of this machine
        // only.
        .flag("-mmacosx-version-min=11.0")
        .compile("nyx_voice_engine");
}

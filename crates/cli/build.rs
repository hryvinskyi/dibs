//! Names the target triple this binary is built for, so a self-update fetches that platform's
//! release archive, and rebuilds when the trusted release key changes. On macOS it also lets the
//! integration tests find Swift's runtime, which the host process they talk to is linked with; the
//! binary itself needs nothing of it.

fn main() {
    let target = std::env::var("TARGET").unwrap_or_default();
    println!("cargo:rustc-env=YW_TARGET={target}");
    println!("cargo:rerun-if-changed=../../keys/release.pub");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-arg-tests=-Wl,-rpath,/usr/lib/swift");
    }
    println!("cargo:rerun-if-changed=build.rs");
}

//! Lets this crate's binary, tests and examples find Swift's runtime, which the authentication they
//! link is built with. Nothing of it is needed on another system.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo::rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    }
}

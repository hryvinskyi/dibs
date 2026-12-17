//! Lets this crate's binaries, tests and examples link and find Swift's runtime, which the
//! authentication is built with.
//!
//! The folder to link from reaches the crates that depend on this one. The linker argument does not, so
//! each of them that makes a program gives it in a build script of its own.

use std::error::Error;
use std::path::Path;
use std::process::Command;

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-env-changed=DEVELOPER_DIR");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return Ok(());
    }
    let found = Command::new("/usr/bin/xcrun")
        .args(["--find", "swiftc"])
        .output()?;
    if !found.status.success() {
        return Err("xcrun finds no swiftc: install Apple's command line tools".into());
    }
    let compiler = String::from_utf8(found.stdout)?;
    let libraries = Path::new(compiler.trim())
        .parent()
        .ok_or("swiftc is in no folder")?
        .join("../lib/swift/macosx")
        .canonicalize()?;
    println!(
        "cargo::rustc-link-search=native={}",
        libraries
            .to_str()
            .ok_or("the folder of Swift's libraries is not UTF-8 text")?
    );
    println!("cargo::rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    Ok(())
}

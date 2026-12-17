//! The approval window as it is put together, laid out and never shown.
//!
//! AppKit works on the main thread alone, and the usual harness runs every test in another one. So this
//! program has none, and runs its checks one after the other itself.

use std::process::ExitCode;

#[cfg(test)]
#[cfg(target_os = "macos")]
mod checks;

#[cfg(target_os = "macos")]
fn main() -> ExitCode {
    let Some(main) = objc2::MainThreadMarker::new() else {
        eprintln!("this has to run on the main thread");
        return ExitCode::FAILURE;
    };
    objc2_app_kit::NSApplication::sharedApplication(main);
    println!("\nrunning {} tests", checks::ALL.len());
    for (name, check) in checks::ALL {
        print!("test {name} ... ");
        objc2::rc::autoreleasepool(|_| check(main));
        println!("ok");
    }
    println!(
        "\ntest result: ok. {} passed; 0 failed\n",
        checks::ALL.len()
    );
    ExitCode::SUCCESS
}

#[cfg(not(target_os = "macos"))]
fn main() -> ExitCode {
    println!("there are no windows on this system, so nothing was checked");
    ExitCode::SUCCESS
}

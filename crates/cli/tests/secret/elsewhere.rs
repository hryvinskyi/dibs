use std::process::Command;

#[test]
fn it_says_that_it_needs_macos() {
    let output = Command::new(env!("CARGO_BIN_EXE_yw"))
        .args(["secret", "list"])
        .output()
        .unwrap();
    let said = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(2), "{said}");
    assert!(said.contains("needs macOS"), "{said}");
}

use std::process::Command;

use yw_secret_host::Places;

use super::support::example;

#[test]
fn the_environment_a_process_is_started_with_does_not_move_its_places() {
    // What the record holds, asked for by a program that does not look at `HOME` either.
    let record = Command::new("/usr/bin/perl")
        .args(["-e", r#"print map { "$_\n" } (getpwuid($<))[0, 8, 7]"#])
        .output()
        .unwrap();
    let record = String::from_utf8(record.stdout).unwrap();
    let places = Places::under(record.lines().nth(2).unwrap().as_ref());
    let expected = [
        places.directory(),
        places.socket(),
        places.lock_file(),
        places.vault_pointer(),
    ]
    .iter()
    .fold(record, |text, path| format!("{text}{}\n", path.display()));

    let elsewhere = tempfile::tempdir().unwrap();
    let mut program = Command::new(example("print_places"));
    for variable in [
        "HOME",
        "PATH",
        "SHELL",
        "USER",
        "LOGNAME",
        "TMPDIR",
        "YW_STATE_DIR",
        "XDG_STATE_HOME",
    ] {
        program.env(variable, elsewhere.path());
    }
    let printed = program.output().unwrap();

    assert_eq!(String::from_utf8(printed.stdout).unwrap(), expected);
}

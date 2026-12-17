//! Setting a value, and the names that are listed afterwards.

use std::fs::{self, File};
use std::io::Seek;
use std::process::Stdio;
use std::sync::Arc;

use yw_secret::fakes::FakeVault;
use yw_secret::model::SecretName;
use yw_secret::ports::Vault;

use crate::machine::{Machine, SECRET, VALUE, finish};
use crate::support::Said;

#[test]
fn the_value_typed_in_the_window_is_stored_and_what_is_piped_in_is_not_even_read() {
    let mut machine = Machine::new();
    let vault = Arc::new(FakeVault::default());
    machine.ports.vault = vault.clone();
    let _serving = machine.serve();
    let none = machine.said(&["list"]);
    assert_eq!(none.status, 0, "{none:?}");
    assert_eq!(machine.data(&["list"])["names"], serde_json::json!([]));

    let piped = machine.folder.join("piped");
    fs::write(&piped, "piped words\n").unwrap();
    let mut piped = File::open(&piped).unwrap();
    let mut set = machine.yw(&["set", SECRET]);
    set.stdin(Stdio::from(piped.try_clone().unwrap()));
    let set = Said::of(&finish(set));

    assert_eq!(set.status, 0, "{set:?}");
    assert!(set.err.contains("was not read"), "{set:?}");
    assert!(set.out.contains(SECRET), "{set:?}");
    // The two processes share the place in the file up to which it was read.
    assert_eq!(piped.stream_position().unwrap(), 0);
    let name = SecretName::parse(SECRET).unwrap();
    let kept = vault.open().unwrap();
    assert_eq!(kept.value(&name).unwrap().expose(), VALUE);

    let listed = machine.said(&["list"]);
    assert_eq!((listed.status, listed.out.as_str()), (0, "deploy-token\n"));
    let data = machine.data(&["list"]);
    assert_eq!(data, serde_json::json!({"names": [SECRET]}));

    let again = machine.said(&["set", SECRET]);
    assert!(!again.err.contains("was not read"), "{again:?}");
    assert!(again.err.contains("in the window"), "{again:?}");
}

#[test]
fn a_secret_that_is_set_again_says_how_many_rules_ended() {
    let machine = Machine::new();
    machine.program("tool", "#!/bin/sh\n");
    let _serving = machine.serve_with_the_secret();
    let ran = finish(machine.run(&[], "./tool"));
    assert!(ran.status.success(), "{ran:?}");

    let set = machine.said(&["set", SECRET]);
    assert!(set.out.contains("1 rule "), "{set:?}");
    let data = machine.data(&["set", SECRET]);
    assert_eq!(data, serde_json::json!({"name": SECRET, "rules_ended": 0}));
}

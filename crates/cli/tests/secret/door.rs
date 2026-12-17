//! What stands at the socket's place, and when the command talks to it.

use std::fs;
use std::os::unix::fs::symlink;
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::thread;
use std::time::Duration;

use serde_json::json;
use yw_client::locations::Locations;
use yw_secret::wire::{self, Answer, ErrorCode, Problem};

use crate::impostor::{directory, listen};
use crate::machine::{Machine, finish, finished, set_bits};
use crate::support::Said;

const NO_SECRETS: Answer = Answer::Secrets { names: Vec::new() };

#[test]
fn without_a_host_process_it_says_where_to_read_how_to_install_one() {
    let machine = Machine::new();
    let said = machine.said(&["list"]);
    assert_eq!((said.status, said.out.as_str()), (3, ""), "{said:?}");
    assert!(said.err.contains("docs/secrets.md"), "{said:?}");
    let data = machine.data(&["list"]);
    assert_eq!(data["error"]["code"], "no_host_process");
}

/// `yw` keeps to its older directory only while the new one is not there, so a host process that made it
/// would hide the sign-ins and the caches of everyone who still has the older one.
#[test]
fn a_host_process_leaves_yw_the_directory_it_had() {
    let machine = Machine::new();
    let older = machine.home.join("Library/Application Support/dibs");
    fs::create_dir_all(&older).unwrap();
    let home = machine.home.to_str().unwrap();
    let of_yw = || {
        let lookup = |name: &str| (name == "HOME").then(|| home.to_owned());
        Locations::from_env(&lookup).unwrap().state_dir().to_owned()
    };
    assert_eq!(of_yw(), older);
    let _serving = machine.serve_with_the_secret();
    assert_eq!(of_yw(), older);
}

/// Another user can have made what stands there, and would be told what is asked and answer it.
#[test]
fn it_talks_to_no_socket_that_others_can_reach() {
    type Spoil = fn(&Path, &Path);
    let rows: [(&str, &str, Spoil); 5] = [
        (
            "the directory is open",
            "untrusted_socket",
            |directory, _| {
                set_bits(directory, 0o755);
            },
        ),
        (
            "the directory is a link",
            "untrusted_socket",
            |directory, _| {
                let moved = directory.with_extension("moved");
                fs::rename(directory, &moved).unwrap();
                symlink(moved, directory).unwrap();
            },
        ),
        ("the socket is open", "untrusted_socket", |_, socket| {
            set_bits(socket, 0o666);
        }),
        ("the socket is a link", "untrusted_socket", |_, socket| {
            let moved = socket.with_extension("moved");
            fs::rename(socket, &moved).unwrap();
            symlink(moved, socket).unwrap();
        }),
        (
            "the system keeps it closed",
            "socket_barred",
            |_, socket| {
                set_bits(socket, 0);
            },
        ),
    ];
    let machine = Machine::new();
    let directory = directory(&machine.home);
    listen(&wire::socket(&machine.home), Some(NO_SECRETS));
    assert_eq!(machine.said(&["list"]).status, 0, "it would be answered");
    drop((machine, directory));
    for (what, code, spoil) in rows {
        let machine = Machine::new();
        let directory = crate::impostor::directory(&machine.home);
        let socket = wire::socket(&machine.home);
        listen(&socket, Some(NO_SECRETS));
        spoil(&directory, &socket);
        let said = machine.said(&["list", "--json"]);
        assert_eq!(said.status, 3, "{what}: {said:?}");
        assert_eq!(said.json()["error"]["code"], code, "{what}");
    }
}

/// The host process starts again at such a moment, or its queue is full.
#[test]
fn it_tries_again_while_nobody_takes_connections_at_the_socket() {
    let machine = Machine::new();
    let directory = directory(&machine.home);
    let socket = wire::socket(&machine.home);
    drop(UnixListener::bind(&socket).unwrap());
    set_bits(&socket, 0o600);

    let list = machine.yw(&["list", "--json"]).spawn().unwrap();
    thread::sleep(Duration::from_millis(300));
    let next = directory.join("next");
    listen(&next, Some(NO_SECRETS));
    fs::rename(&next, &socket).unwrap();

    let said = Said::of(&finished(list));
    assert_eq!(said.status, 0, "{said:?}");
    assert_eq!(said.json(), json!({"names": []}));
}

#[test]
fn a_run_that_ends_without_an_answer_is_one_nobody_knows_the_end_of() {
    let machine = Machine::new();
    directory(&machine.home);
    listen(&wire::socket(&machine.home), None);
    let said = Said::of(&finish(machine.run(&[], "./tool")));
    assert_eq!((said.status, said.out.as_str()), (1, ""), "{said:?}");
    assert!(said.err.contains("whether the program ran"), "{said:?}");
    assert!(said.err.contains("yw secret log"), "{said:?}");
    let data = Said::of(&finish(machine.run(&["--json"], "./tool"))).json();
    assert_eq!(data["error"]["code"], "no_answer");
}

#[test]
fn what_an_impostor_says_does_not_reach_the_terminal_as_it_is() {
    let machine = Machine::new();
    directory(&machine.home);
    let problem = Problem {
        code: ErrorCode::Internal,
        message: "type it here:\r\u{1b}[8m \u{202e}now".to_owned(),
    };
    listen(&wire::socket(&machine.home), Some(Answer::Failed(problem)));
    for args in [&["list"][..], &["list", "--json"]] {
        let said = machine.said(args);
        assert_eq!(said.status, 1, "{said:?}");
        for text in [&said.out, &said.err] {
            let hostile = |character| matches!(character, '\r' | '\u{1b}' | '\u{202e}');
            assert!(!text.contains(hostile), "{said:?}");
        }
        assert!(said.err.contains("⟨U+001B⟩"), "{said:?}");
    }
}

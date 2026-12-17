//! One host process over one set of places: how it takes them, and what it does when they are taken
//! from it.

use std::fs::{self, File, TryLockError};
use std::os::unix::fs::{FileTypeExt, MetadataExt, symlink};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use yw_secret::wire::{Answer, Request};
use yw_secret_host::{End, Fault, HostError, Places};

use super::machine::{FAILED_AFTER, Machine};
use super::support::{bits, in_time, set_bits};

const NO_SECRETS: Answer = Answer::Secrets { names: Vec::new() };

#[test]
fn a_second_host_process_changes_nothing_and_the_first_one_goes_on() {
    let machine = Machine::new();
    let first = machine.serve();
    let socket = machine.home.places().socket();
    let before = fs::metadata(&socket).unwrap().ino();

    let (stepped, steps) = mpsc::channel();
    let second = machine
        .host()
        .at_start(move |_| stepped.send(()).unwrap())
        .serve(&machine.home.places());

    assert!(matches!(second, Err(HostError::AnotherRuns)));
    assert!(steps.try_recv().is_err(), "it tidied what is not its own");
    assert_eq!(fs::metadata(&socket).unwrap().ino(), before);
    assert_eq!(machine.ask(&Request::List), NO_SECRETS);

    drop(first);
    assert!(!socket.exists());
    let _next = machine.serve();
    assert_eq!(machine.ask(&Request::List), NO_SECRETS);
}

#[test]
fn what_is_tidied_at_the_start_is_tidied_under_the_lock_and_before_anyone_is_answered() {
    let machine = Machine::new();
    let places = machine.home.places();
    places.open_directory().unwrap();
    // The socket a process left that ended without a word.
    drop(UnixListener::bind(places.socket()).unwrap());
    let (stepped, steps) = mpsc::channel();
    let _serving = machine
        .host()
        .at_start({
            let places = places.clone();
            move |_| {
                let lock = File::open(places.lock_file()).unwrap();
                let locked = matches!(lock.try_lock(), Err(TryLockError::WouldBlock));
                let reached = UnixStream::connect(places.socket()).is_ok();
                stepped.send((locked, reached)).unwrap();
            }
        })
        .serve(&places)
        .unwrap();
    assert_eq!(steps.try_recv(), Ok((true, false)));
    assert_eq!(machine.ask(&Request::List), NO_SECRETS);
}

#[test]
fn the_socket_is_made_for_this_user_alone_whatever_stands_in_its_place() {
    type Plant = fn(&Path);
    let plants: [(&str, Plant); 4] = [
        ("nothing", |_| {}),
        ("a file", |path| fs::write(path, "x").unwrap()),
        ("a directory", |path| {
            fs::create_dir_all(path.join("inner")).unwrap();
        }),
        ("a link", |path| {
            fs::write(path.with_extension("kept"), "x").unwrap();
            symlink(path.with_extension("kept"), path).unwrap();
        }),
    ];
    for (what, plant) in plants {
        let machine = Machine::new();
        let places = machine.home.places();
        places.open_directory().unwrap();
        plant(&places.socket());
        let _serving = machine.serve();
        let found = fs::symlink_metadata(places.socket()).unwrap();
        assert!(found.file_type().is_socket(), "{what}");
        assert_eq!(bits(&places.socket()), 0o600, "{what}");
        assert_eq!(bits(&places.directory()), 0o700, "{what}");
        if what == "a link" {
            assert!(places.socket().with_extension("kept").is_file());
        }
        assert_eq!(machine.ask(&Request::List), NO_SECRETS, "{what}");
    }
}

#[test]
fn a_host_process_that_cannot_have_its_places_to_itself_does_not_start() {
    let refused = |machine: &Machine, places: &Places| {
        machine
            .host()
            .at_start(|_| panic!("it has no place to tidy"))
            .serve(places)
            .map(drop)
            .unwrap_err()
    };
    let machine = Machine::new();
    let places = machine.home.places();
    places.open_directory().unwrap();

    set_bits(&places.directory(), 0o755);
    let error = refused(&machine, &places);
    assert!(
        matches!(&error, HostError::Refused { path, fault: Fault::OpenToOthers } if *path == places.directory()),
        "{error:?}"
    );
    set_bits(&places.directory(), 0o700);

    symlink(machine.home.path.join("elsewhere"), places.lock_file()).unwrap();
    let error = refused(&machine, &places);
    assert!(
        matches!(&error, HostError::Refused { path, fault: Fault::NotAFile } if *path == places.lock_file()),
        "{error:?}"
    );
    assert!(!machine.home.path.join("elsewhere").exists());

    // The system takes no longer path for a socket than some hundred bytes.
    let home = machine.home.path.join("h".repeat(90));
    fs::create_dir(&home).unwrap();
    let places = Places::under(&home);
    let error = refused(&machine, &places);
    assert!(
        matches!(&error, HostError::Refused { path, fault: Fault::PathTooLong } if *path == places.socket()),
        "{error:?}"
    );
}

/// Whoever took the name away gets no answer of this process, so it ends and another can start.
#[test]
fn a_host_process_whose_places_are_taken_ends_and_leaves_what_is_there_now() {
    type Take = fn(&Places);
    let takes: [(&str, Take); 3] = [
        ("its socket is another one", |places| {
            fs::remove_file(places.socket()).unwrap();
            drop(UnixListener::bind(places.socket()).unwrap());
        }),
        ("its lock is on no file of that name", |places| {
            fs::remove_file(places.lock_file()).unwrap();
        }),
        ("its directory is elsewhere", |places| {
            let away = places.directory().with_extension("away");
            fs::rename(places.directory(), away).unwrap();
        }),
    ];
    for (what, take) in takes {
        let mut machine = Machine::new();
        machine.limits.looking = Duration::from_millis(50);
        let places = machine.home.places();
        let serving = machine.serve();
        take(&places);
        assert_eq!(in_time(move || serving.wait()), End::Displaced, "{what}");
        if what == "its socket is another one" {
            assert!(places.socket().exists(), "it is not this one's to delete");
        }
        let _next = machine.serve();
        assert_eq!(machine.ask(&Request::List), NO_SECRETS, "{what}");
    }
}

#[test]
fn a_host_process_that_is_told_to_end_ends_once_its_windows_are_closed() {
    let mut machine = Machine::new();
    let (window, opens, closes) = super::machine::OpenWindow::new();
    machine.ports.approver = std::sync::Arc::new(window);
    machine.home.program("tool", "#!/bin/sh\n");
    let host = machine.host();
    let stop = host.stopper();
    let serving = host.serve(&machine.home.places()).unwrap();
    machine.ask(&super::machine::set(super::machine::SECRET));
    let mut caller = machine.call();
    caller.greet();
    caller.send(&machine.home.run("tool"));
    opens.recv_timeout(FAILED_AFTER).unwrap();

    stop.stop();

    assert_eq!(in_time(move || serving.wait()), End::Told);
    closes.try_recv().expect("it waits for the window to close");
    assert!(!machine.home.places().socket().exists());
}

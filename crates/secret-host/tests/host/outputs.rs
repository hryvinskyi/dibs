use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use yw_secret::fakes::CountingRandom;
use yw_secret::model::{CapturedStream, OutputKey, ProgramOutput, RunId, StreamEnd};
use yw_secret::ports::{OutputStore, OutputStoreError};
use yw_secret_host::SealedOutputs;

use super::support::{Home, only_file, set_bits};

fn key() -> OutputKey {
    OutputKey::from_bytes([4; 32])
}

fn run(number: u8) -> RunId {
    RunId::from_bytes([number; 8])
}

fn output(stdout: &[u8], stderr: &[u8]) -> ProgramOutput {
    let stream = |bytes: &[u8], end| CapturedStream {
        bytes: bytes.to_vec().into(),
        end,
    };
    ProgramOutput {
        stdout: stream(stdout, StreamEnd::RoomRanOut),
        stderr: stream(stderr, StreamEnd::Whole),
    }
}

fn store(home: &Home) -> SealedOutputs {
    SealedOutputs::new(home.places(), Arc::new(CountingRandom::default()))
}

/// The directory the outputs are in.
fn kept_in(home: &Home) -> PathBuf {
    home.places().open_outputs().unwrap().path().to_owned()
}

#[test]
fn a_kept_output_is_read_back_and_its_file_does_not_hold_the_text() {
    let home = Home::new();
    let written = output(b"the first made-up text", b"the second made-up text");
    store(&home).keep(run(1), &key(), &written).unwrap();

    let file = fs::read(only_file(&kept_in(&home))).unwrap();
    for text in [&written.stdout.bytes, &written.stderr.bytes] {
        for part in text.windows(6) {
            assert!(!file.windows(6).any(|window| window == part));
        }
    }
    assert_eq!(store(&home).read(run(1), &key()).unwrap(), written);
}

#[test]
fn an_output_is_read_as_that_of_its_run_under_its_key_and_as_it_was_sealed() {
    let home = Home::new();
    let outputs = store(&home);
    outputs.keep(run(1), &key(), &output(b"one", b"")).unwrap();
    let path = only_file(&kept_in(&home));
    let sealed = fs::read(&path).unwrap();
    let unreadable =
        |run, key: &OutputKey| matches!(outputs.read(run, key), Err(OutputStoreError::Unreadable));

    let other_key = OutputKey::from_bytes([5; 32]);
    assert!(unreadable(run(1), &other_key), "another key");

    let mut changed = sealed.clone();
    *changed.last_mut().unwrap() ^= 1;
    fs::write(&path, changed).unwrap();
    assert!(unreadable(run(1), &key()), "a byte changed");

    fs::write(&path, &sealed[..5]).unwrap();
    assert!(unreadable(run(1), &key()), "only its beginning");

    outputs.keep(run(2), &key(), &output(b"two", b"")).unwrap();
    fs::write(&path, &sealed).unwrap();
    let other = fs::read_dir(kept_in(&home))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|found| *found != path)
        .unwrap();
    fs::rename(&path, other).unwrap();
    assert!(unreadable(run(2), &key()), "that of another run");
    let gone = outputs.read(run(1), &key());
    assert!(matches!(gone, Err(OutputStoreError::Absent)));
}

#[test]
fn no_two_outputs_are_sealed_with_the_same_nonce_and_none_without_one() {
    let home = Home::new();
    let random = Arc::new(CountingRandom::default());
    let outputs = SealedOutputs::new(home.places(), random.clone());
    for number in [1, 2] {
        outputs
            .keep(run(number), &key(), &output(b"the same text", b""))
            .unwrap();
    }
    let sealed: Vec<_> = fs::read_dir(kept_in(&home))
        .unwrap()
        .map(|entry| fs::read(entry.unwrap().path()).unwrap())
        .collect();
    // The same text under the same key differs in all its length only under another nonce.
    let same = sealed[0].iter().zip(&sealed[1]).filter(|(a, b)| a == b);
    assert!(same.count() < sealed[0].len() / 4);

    random.set_failing(true);
    let refused = outputs.keep(run(3), &key(), &output(b"", b""));
    assert!(matches!(refused, Err(OutputStoreError::Unavailable(_))));
    assert_eq!(fs::read_dir(kept_in(&home)).unwrap().count(), 2);
}

#[test]
fn the_newest_twenty_are_kept() {
    let home = Home::new();
    let outputs = store(&home);
    let keep = |number| {
        outputs
            .keep(run(number), &key(), &output(&[number], b""))
            .unwrap();
    };
    // A file system may tell two times apart only when they are some milliseconds from each other.
    for number in [200, 100] {
        keep(number);
        thread::sleep(Duration::from_millis(30));
    }
    (1..=18).for_each(keep);
    outputs.read(run(200), &key()).unwrap();
    keep(19);

    let gone = outputs.read(run(200), &key());
    assert!(matches!(gone, Err(OutputStoreError::Absent)));
    for number in (1..=19).chain([100]) {
        let read = outputs.read(run(number), &key()).unwrap();
        assert_eq!(read.stdout.bytes.as_slice(), [number]);
    }
}

#[test]
fn forgetting_deletes_every_output_also_one_another_program_changed_the_rights_of() {
    let home = Home::new();
    let outputs = store(&home);
    outputs.forget_all().unwrap();
    outputs.keep(run(1), &key(), &output(b"one", b"")).unwrap();
    set_bits(&only_file(&kept_in(&home)), 0o004);
    outputs.keep(run(2), &key(), &output(b"two", b"")).unwrap();

    outputs.forget_all().unwrap();
    assert_eq!(fs::read_dir(kept_in(&home)).unwrap().count(), 0);
}

#[test]
fn an_output_of_the_most_a_program_may_write_is_read_and_a_longer_file_is_not() {
    let home = Home::new();
    let outputs = store(&home);
    let most = output(&vec![7; ProgramOutput::MAX_BYTES - 1], b"8");
    outputs.keep(run(1), &key(), &most).unwrap();
    assert!(outputs.read(run(1), &key()).unwrap() == most);

    let more = output(&vec![7; ProgramOutput::MAX_BYTES], b"8");
    outputs.keep(run(2), &key(), &more).unwrap();
    let refused = outputs.read(run(2), &key());
    assert!(matches!(refused, Err(OutputStoreError::Unreadable)));
}

#[test]
fn no_output_goes_through_a_link_in_place_of_their_directory() {
    let home = Home::new();
    let elsewhere = tempfile::tempdir().unwrap();
    let place = kept_in(&home);
    fs::remove_dir(&place).unwrap();
    symlink(elsewhere.path(), &place).unwrap();

    let refused = store(&home).keep(run(1), &key(), &output(b"one", b""));
    assert!(matches!(refused, Err(OutputStoreError::Unavailable(_))));
    assert_eq!(fs::read_dir(elsewhere.path()).unwrap().count(), 0);
}

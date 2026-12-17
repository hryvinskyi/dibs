use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::thread;

use time::OffsetDateTime;
use yw_secret::model::{
    ChainState, JournalEntry, JournalEvent, JournalKey, JournalReading, SecretName, VaultId,
};
use yw_secret::ports::Journal;
use yw_secret_host::JournalFile;

use super::support::{Home, only_file};

const VAULT: VaultId = VaultId::from_bytes([1; 16]);

fn key() -> JournalKey {
    JournalKey::from_bytes([2; 32])
}

fn set(name: &str) -> JournalEntry {
    JournalEntry {
        at: OffsetDateTime::UNIX_EPOCH,
        event: JournalEvent::SecretSet {
            secret: SecretName::parse(name).unwrap(),
        },
    }
}

/// Appends as a host process that was just started does.
fn append(home: &Home, name: &str) {
    JournalFile::new(home.places())
        .append(VAULT, &key(), &set(name))
        .unwrap();
}

fn read(home: &Home) -> JournalReading {
    JournalFile::new(home.places()).read(VAULT, &key()).unwrap()
}

/// Where the one journal of `home` is.
fn file(home: &Home) -> PathBuf {
    only_file(home.places().open_journals().unwrap().path())
}

#[test]
fn a_journal_goes_on_after_a_crash_between_two_lines_and_within_one() {
    let home = Home::new();
    assert_eq!(read(&home).entries, []);
    append(&home, "first");
    append(&home, "second");
    assert_eq!(read(&home).entries, [set("first"), set("second")]);
    assert_eq!(read(&home).chain, ChainState::Holds);

    append(&home, "torn");
    let mut torn = fs::read(file(&home)).unwrap();
    torn.truncate(torn.len() - 30);
    fs::write(file(&home), &torn).unwrap();
    append(&home, "third");
    append(&home, "fourth");

    let reading = read(&home);
    let expected = ["first", "second", "third", "fourth"].map(set);
    assert_eq!(reading.entries, expected);
    assert_eq!(reading.chain, ChainState::Torn { line: 3 });
    assert!(fs::read(file(&home)).unwrap().starts_with(&torn));
}

#[test]
fn a_line_taken_out_of_the_file_is_reported() {
    let home = Home::new();
    for name in ["first", "second", "third"] {
        append(&home, name);
    }
    let text = fs::read_to_string(file(&home)).unwrap();
    let left: String = text
        .split_inclusive('\n')
        .enumerate()
        .filter(|(index, _)| *index != 1)
        .map(|(_, line)| line)
        .collect();
    fs::write(file(&home), left).unwrap();

    let reading = read(&home);
    assert_eq!(reading.entries, [set("first")]);
    assert_eq!(reading.chain, ChainState::Broken { line: 2 });
}

#[test]
fn appends_from_several_threads_make_one_chain() {
    let home = Home::new();
    let journal = JournalFile::new(home.places());
    let journal = &journal;
    let names: Vec<Vec<String>> = (0..8)
        .map(|thread| (0..5).map(|turn| format!("s{thread}-{turn}")).collect())
        .collect();
    thread::scope(|scope| {
        for names in &names {
            scope.spawn(move || {
                for name in names {
                    journal.append(VAULT, &key(), &set(name)).unwrap();
                }
            });
        }
    });

    let reading = read(&home);
    assert_eq!(reading.chain, ChainState::Holds);
    for names in names {
        let written: Vec<_> = names.iter().map(|name| set(name)).collect();
        let found: Vec<_> = reading
            .entries
            .iter()
            .filter(|entry| written.contains(entry))
            .cloned()
            .collect();
        assert_eq!(found, written);
    }
    assert_eq!(reading.entries.len(), 40);
}

#[test]
fn each_vault_has_a_journal_of_its_own() {
    let home = Home::new();
    let other = VaultId::from_bytes([3; 16]);
    append(&home, "first");
    let journal = JournalFile::new(home.places());
    assert_eq!(journal.read(other, &key()).unwrap().entries, []);
    journal.append(other, &key(), &set("other")).unwrap();
    assert_eq!(read(&home).entries, [set("first")]);
    assert_eq!(journal.read(other, &key()).unwrap().entries, [set("other")]);
}

#[test]
fn a_journal_is_neither_written_nor_read_through_a_link() {
    let home = Home::new();
    append(&home, "first");
    let elsewhere = home.path.join("elsewhere");
    let path = file(&home);
    fs::rename(&path, &elsewhere).unwrap();
    let before = fs::read(&elsewhere).unwrap();
    symlink(&elsewhere, &path).unwrap();

    let journal = JournalFile::new(home.places());
    assert!(journal.append(VAULT, &key(), &set("second")).is_err());
    assert!(journal.read(VAULT, &key()).is_err());
    assert_eq!(fs::read(&elsewhere).unwrap(), before);
}

#[test]
fn a_file_too_large_for_a_journal_is_not_taken_for_one() {
    let home = Home::new();
    append(&home, "first");
    let path = file(&home);
    let length = 256 * 1024 * 1024 + 1;
    let grown = fs::OpenOptions::new().write(true).open(&path).unwrap();
    grown.set_len(length).unwrap();

    let journal = JournalFile::new(home.places());
    assert!(journal.append(VAULT, &key(), &set("second")).is_err());
    assert!(journal.read(VAULT, &key()).is_err());
    assert_eq!(fs::metadata(&path).unwrap().len(), length);
}

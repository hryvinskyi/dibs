use time::OffsetDateTime;
use yw_secret::model::{JournalEvent, SecretName};

use super::*;

/// A line of the form whole lines have, `length` bytes long with its line break.
fn line(length: usize) -> Vec<u8> {
    let [before, after] = [
        format!("{{\"mark\":\"{}\",\"entry\":\"", "0".repeat(64)),
        "\"}\n".into(),
    ];
    let filled = "x".repeat(length - before.len() - after.len());
    [before, filled, after].concat().into_bytes()
}

/// The line that comes after `end`.
fn next(end: JournalEnd) -> Vec<u8> {
    let entry = JournalEntry {
        at: OffsetDateTime::UNIX_EPOCH,
        event: JournalEvent::SecretSet {
            secret: SecretName::parse("first").unwrap(),
        },
    };
    entry
        .next_line(&end, &JournalKey::from_bytes([2; 32]))
        .unwrap()
}

/// Every run writes several lines, one after the other for all runs, and a journal is never made shorter.
#[test]
fn no_more_is_read_of_a_long_journal_than_its_last_lines_need() {
    let long = line(1000).repeat(5000);
    let rows = [
        ("a whole last line", Vec::new(), 100_000),
        ("a long torn one after it", vec![b'x'; 300_000], 1_500_000),
    ];
    for (what, torn, most) in rows {
        let journal = [long.as_slice(), &torn].concat();
        let mut read = 0;
        let end = read_end(u64::try_from(journal.len()).unwrap(), |from, bytes| {
            let from = usize::try_from(from).unwrap();
            read += bytes.len();
            bytes.copy_from_slice(&journal[from..][..bytes.len()]);
            Ok(())
        })
        .unwrap();
        assert_eq!(next(end), next(JournalEnd::whole(journal)), "{what}");
        assert!(read <= most, "{what}: {read} bytes were read");
    }
}

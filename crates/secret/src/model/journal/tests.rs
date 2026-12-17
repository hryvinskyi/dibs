use std::collections::BTreeSet;

use time::OffsetDateTime;

use crate::model::testing::{Sample, secret};
use crate::model::*;

fn key() -> JournalKey {
    JournalKey::from_bytes([2; 32])
}

fn item(label: &str) -> Option<ItemLabel> {
    Some(ItemLabel::parse(label).unwrap())
}

fn used() -> JournaledUse {
    JournaledUse {
        run: RunId::from_bytes([1; 8]),
        key: OperationKey::from_bytes([5; 32]),
        secrets: BTreeSet::from([secret("api-token"), secret("deploy-password")]),
        item: item("acme/widgets#42"),
    }
}

fn entry(event: JournalEvent) -> JournalEntry {
    JournalEntry {
        at: OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap(),
        event,
    }
}

/// An entry of every kind, in the order of a run and what may come after it.
fn every_kind() -> Vec<JournalEntry> {
    [
        JournalEvent::Asked(used()),
        JournalEvent::Approved {
            used: used(),
            scope: Scope::Always,
        },
        JournalEvent::RuleSaved(used()),
        JournalEvent::Starting(used()),
        JournalEvent::Ended {
            used: used(),
            how: RunEnd::Program(Ended::Status(3)),
        },
        JournalEvent::Ended {
            used: used(),
            how: RunEnd::NotStarted(WhyNot::Changed),
        },
        JournalEvent::Refused {
            used: JournaledUse {
                item: None,
                ..used()
            },
            why: WhyNot::TimedOut,
        },
        JournalEvent::RuleRevoked {
            key: used().key,
            secrets: used().secrets,
        },
        JournalEvent::SecretSet {
            secret: secret("api-token"),
        },
        JournalEvent::OutputOpened { run: used().run },
    ]
    .map(entry)
    .into()
}

/// `journal` with `entry` appended as the journal's adapter does.
fn append(journal: &[u8], entry: &JournalEntry) -> Vec<u8> {
    [
        journal,
        &entry
            .next_line(&JournalEnd::whole(journal.to_vec()), &key())
            .unwrap(),
    ]
    .concat()
}

fn written(entries: &[JournalEntry]) -> Vec<u8> {
    entries
        .iter()
        .fold(Vec::new(), |journal, entry| append(&journal, entry))
}

#[test]
fn a_journal_is_read_back_as_it_was_written() {
    let entries = every_kind();
    assert_eq!(
        JournalReading::verify(&written(&entries), &key()),
        JournalReading {
            entries,
            chain: ChainState::Holds,
        }
    );
}

/// A later build must read what this one wrote. The marks were computed from the documented encoding by
/// another program.
#[test]
fn a_known_journal_is_written_as_journals_are_stored() {
    let used = r#""run":"0101010101010101","key":"0505050505050505050505050505050505050505050505050505050505050505","secrets":["api-token","deploy-password"],"item":"acme/widgets#42""#;
    let first = format!(
        r#"{{"mark":"aab34b64a50601547249849b87e8af310b6364de66660faf8ff381747cfff84b","entry":{{"at":"2027-01-15T08:00:00Z","kind":"asked",{used}}}}}"#
    );
    let torn = r#"{"mark":"00"#;
    let last = format!(
        r#"{{"mark":"40d768ab74d591b93ec2f0feef7eb534a03c9acbdae5f159489b0aaf065e0254","entry":{{"at":"2027-01-15T08:00:00Z","kind":"ended",{used},"how":{{"program":{{"status":3}}}}}}}}"#
    );
    let entries = every_kind();
    let journal = append(b"", &entries[0]);
    let journal = append(&[&journal, torn.as_bytes()].concat(), &entries[4]);
    assert_eq!(
        String::from_utf8(journal).unwrap(),
        format!("{first}\n{torn}\n{last}\n")
    );
}

/// The lines of a journal of six, each with its line break.
fn six_lines() -> Vec<Vec<u8>> {
    written(&every_kind()[..6])
        .split_inclusive(|byte| *byte == b'\n')
        .map(<[u8]>::to_vec)
        .collect()
}

fn replace(line: &mut Vec<u8>, from: &str, to: &str) {
    let text = String::from_utf8(line.clone()).unwrap();
    assert!(text.contains(from));
    *line = text.replace(from, to).into_bytes();
}

#[test]
fn a_changed_removed_or_moved_line_is_named() {
    /// A row: the case, the change, and the number of the first line that does not hold.
    type Row = (&'static str, fn(&mut Vec<Vec<u8>>), u64);
    let rows: [Row; 10] = [
        (
            "an entry changed",
            |lines| replace(&mut lines[2], "rule_saved", "asked"),
            3,
        ),
        (
            "a mark changed",
            |lines| replace(&mut lines[2], "{\"mark\":\"", "{\"mark\":\"0"),
            3,
        ),
        (
            "a mark of another line",
            |lines| {
                let other = lines[3][9..73].to_vec();
                lines[2].splice(9..73, other);
            },
            3,
        ),
        (
            "a line removed",
            |lines| {
                lines.remove(2);
            },
            3,
        ),
        (
            "the first line removed",
            |lines| {
                lines.remove(0);
            },
            1,
        ),
        ("two lines swapped", |lines| lines.swap(2, 3), 3),
        (
            "a line given twice",
            |lines| lines.insert(3, lines[2].clone()),
            4,
        ),
        (
            "a line that is no entry",
            |lines| lines[2] = b"{\"mark\":\n".to_vec(),
            3,
        ),
        (
            "an empty line between two",
            |lines| lines.insert(2, b"\n".to_vec()),
            3,
        ),
        (
            "two lines made one",
            |lines| {
                lines[2].pop();
            },
            3,
        ),
    ];
    for (what, change, line) in rows {
        let mut lines = six_lines();
        change(&mut lines);
        let reading = JournalReading::verify(&lines.concat(), &key());
        assert_eq!(reading.chain, ChainState::Broken { line }, "{what}");
        let before = usize::try_from(line).unwrap() - 1;
        assert_eq!(
            reading.entries,
            every_kind()[..before],
            "{what}: what holds before it, and nothing after it"
        );
    }
}

#[test]
fn a_line_made_without_the_key_does_not_hold() {
    let other = JournalKey::from_bytes([3; 32]);
    let journal = written(&every_kind()[..2]);
    let forged = every_kind()[2]
        .next_line(&JournalEnd::whole(journal.clone()), &other)
        .unwrap();
    let reading = JournalReading::verify(&[journal, forged].concat(), &key());
    assert_eq!(reading.chain, ChainState::Broken { line: 3 });
    assert_eq!(reading.entries, every_kind()[..2]);
}

/// The end of a long journal is all that is read to add to it. What is read may begin anywhere, also where
/// the rest of a damaged line looks like a whole one.
#[test]
fn the_end_of_a_journal_gives_the_line_that_all_of_it_gives_or_none() {
    let lines = six_lines();
    let before = lines[..3].concat();
    let rows = [
        ("whole lines", Vec::new()),
        ("a torn last line", lines[3][..40].to_vec()),
        (
            "two torn last lines and one that only ends as a whole one",
            [b"{\"mark\"\n{\nx".as_slice(), &lines[3]].concat(),
        ),
    ];
    for (what, torn) in rows {
        let journal = [&before, torn.as_slice()].concat();
        let next = |end: JournalEnd| every_kind()[5].next_line(&end, &key()).unwrap();
        let expected = next(JournalEnd::whole(journal.clone()));
        let last_whole = lines[..2].concat().len();
        for from in 1..=journal.len() {
            let found = JournalEnd::of_longer(journal[from..].to_vec()).map(next);
            // A line counts when the break before it was read too.
            let enough = (from < last_whole).then(|| expected.clone());
            assert_eq!(found, enough, "{what}, from byte {from}");
        }
    }
}

/// A crash can leave any beginning of the line that was being written. The next line chains over it as
/// it stands, so nobody can pass another line off as a torn one afterwards.
#[test]
fn a_torn_line_is_told_apart_from_a_changed_one() {
    let entries = every_kind();
    let before = written(&entries[..2]);
    let third = entries[2]
        .next_line(&JournalEnd::whole(before.clone()), &key())
        .unwrap();
    let torn = ChainState::Torn { line: 3 };
    for kept in 1..third.len() - 1 {
        let crashed = [&before, &third[..kept]].concat();
        let reading = JournalReading::verify(&crashed, &key());
        assert_eq!(reading.chain, torn, "{kept} bytes of it");
        assert_eq!(reading.entries, entries[..2], "{kept} bytes of it");

        let gone_on = append(&append(&crashed, &entries[3]), &entries[4]);
        let reading = JournalReading::verify(&gone_on, &key());
        assert_eq!(reading.chain, torn, "{kept} bytes of it, then two lines");
        let others = [&entries[..2], &entries[3..5]].concat();
        assert_eq!(reading.entries, others, "{kept} bytes of it");
    }

    let gone_on = append(&[&before, &third[..20]].concat(), &entries[3]);
    let broken = |journal: &[u8]| JournalReading::verify(journal, &key()).chain;
    let mut changed = gone_on.clone();
    changed[before.len() + 12] ^= 1;
    assert_eq!(broken(&changed), ChainState::Broken { line: 3 });
    let second = written(&entries[..1]).len()..before.len();
    let mut removed = gone_on.clone();
    removed.drain(second);
    assert_eq!(broken(&removed), ChainState::Broken { line: 2 });
}

/// After a crash the journal can end in more than one torn line, or in a line that lacks only its end.
#[test]
fn a_journal_goes_on_after_whatever_a_crash_left() {
    let entries = every_kind();
    let before = written(&entries[..2]);
    let rows = [
        (
            "two torn lines",
            &b"{\"mark\n{\"ma"[..],
            ChainState::Torn { line: 3 },
        ),
        (
            "a torn line that was ended",
            b"{\"mark\n",
            ChainState::Torn { line: 3 },
        ),
    ];
    for (what, left, chain) in rows {
        let journal = append(&[&before, left].concat(), &entries[2]);
        let reading = JournalReading::verify(&journal, &key());
        assert_eq!(reading.chain, chain, "{what}");
        assert_eq!(reading.entries, entries[..3], "{what}");
    }
    let unended = &before[..before.len() - 1];
    let reading = JournalReading::verify(&append(unended, &entries[2]), &key());
    assert_eq!(reading.chain, ChainState::Holds);
    assert_eq!(reading.entries, entries[..3]);
}

/// The text of a summary is handed on, so the test reads all of it.
#[test]
fn a_summary_counts_the_events_of_its_item_and_names_nothing() {
    let sample = Sample::usual();
    let run = RunId::from_bytes([1; 8]);
    let mine = JournaledUse::of(&sample.bind(), run, item("acme/widgets#42"));
    let second = sample.with(|s| s.arguments.truncate(1));
    let again = JournaledUse::of(&second.bind(), run, item("acme/widgets#42"));
    let others = JournaledUse::of(&sample.bind(), run, item("acme/widgets#43"));
    let entries = [
        JournalEvent::Asked(mine.clone()),
        JournalEvent::Asked(again.clone()),
        JournalEvent::Asked(others),
        JournalEvent::Refused {
            used: mine.clone(),
            why: WhyNot::Refused,
        },
        JournalEvent::SecretSet {
            secret: secret("api-token"),
        },
    ]
    .map(entry);

    let summary = ItemSummary::of(&entries, &mine.item.clone().unwrap());
    let keys = BTreeSet::from([mine.key, again.key]);
    assert_eq!(
        serde_json::to_value(&summary).unwrap(),
        serde_json::json!({"counts": {"asked": 2, "refused": 1}, "keys": keys})
    );
}

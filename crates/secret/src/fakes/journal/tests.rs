use time::OffsetDateTime;

use super::*;
use crate::model::testing::secret;
use crate::model::{ChainState, JournalEvent};

fn set(name: &str) -> JournalEntry {
    JournalEntry {
        at: OffsetDateTime::UNIX_EPOCH,
        event: JournalEvent::SecretSet {
            secret: secret(name),
        },
    }
}

#[test]
fn each_vault_has_a_journal_of_its_own_that_a_failure_leaves_as_it_was() {
    let journal = FakeJournal::default();
    let key = JournalKey::from_bytes([2; 32]);
    let [first, second] = [1, 2].map(|id| VaultId::from_bytes([id; 16]));
    journal.append(first, &key, &set("a")).unwrap();
    journal.append(second, &key, &set("b")).unwrap();
    journal.set_failing(true);
    assert!(journal.append(first, &key, &set("c")).is_err());
    assert!(journal.read(first, &key).is_err());
    journal.set_failing(false);
    journal.append(first, &key, &set("d")).unwrap();

    let reading = journal.read(first, &key).unwrap();
    assert_eq!(reading.entries, [set("a"), set("d")]);
    assert_eq!(reading.chain, ChainState::Holds);
    journal.tamper(first, |text| text[0] ^= 1);
    let reading = journal.read(first, &key).unwrap();
    assert_eq!(reading.chain, ChainState::Broken { line: 1 });
    assert_eq!(journal.read(second, &key).unwrap().entries, [set("b")]);
}

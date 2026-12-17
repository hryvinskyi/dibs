use std::collections::BTreeSet;
use std::io;
use std::path::PathBuf;

use time::OffsetDateTime;

use yw_secret::model::{
    AbsolutePath, ChainState, Declined, JournalEntry, JournalEvent, JournalReading, OperationKey,
    RunId, SecretName, UnknownSecret, VaultFormatError,
};
use yw_secret::ports::{
    BindProblem, FileProblem, JournalUnavailable, OutputStoreError, RandomUnavailable, VaultError,
    WindowUnavailable,
};
use yw_secret::use_cases::{Changed, SecretError};
use yw_secret::wire::{ErrorCode, MAX_MESSAGE_BYTES};

use super::{is_fault, newest, problem};
use crate::{Fault, HostError};

/// What a system call says when it fails. It is for the log.
const INSIDE: &str = "an inner reason";

fn failure() -> Box<dyn std::error::Error + Send + Sync> {
    INSIDE.into()
}

#[test]
fn each_reason_has_its_code_and_only_failures_inside_the_process_are_for_the_log() {
    const ASKERS: bool = false;
    const FAULT: bool = true;
    let key = OperationKey::from_bytes([1; 32]);
    let run = RunId::from_bytes([1; 8]);
    let path = AbsolutePath::parse("/work/a").unwrap();
    let secret = SecretName::parse("deploy-token").unwrap();
    let cannot_bind = BindProblem::Program {
        program: "deploy".to_owned(),
        why: FileProblem::Missing,
    };
    let version = VaultFormatError::UnknownVersion { version: 9 };
    let rows: [(SecretError, ErrorCode, bool); 24] = [
        (Declined::Refused.into(), ErrorCode::Refused, ASKERS),
        (Declined::TimedOut.into(), ErrorCode::TimedOut, ASKERS),
        (Declined::Withdrawn.into(), ErrorCode::Withdrawn, ASKERS),
        (
            Declined::Unavailable.into(),
            ErrorCode::PersonUnavailable,
            FAULT,
        ),
        (SecretError::Busy, ErrorCode::Busy, ASKERS),
        (
            UnknownSecret(secret).into(),
            ErrorCode::UnknownSecret,
            ASKERS,
        ),
        (
            SecretError::UnknownRule(key),
            ErrorCode::UnknownRule,
            ASKERS,
        ),
        (
            SecretError::UnknownOutput(run),
            ErrorCode::UnknownOutput,
            ASKERS,
        ),
        (cannot_bind.into(), ErrorCode::CannotBind, ASKERS),
        (Changed::File(path).into(), ErrorCode::Changed, ASKERS),
        (Changed::Secret.into(), ErrorCode::Changed, ASKERS),
        (Changed::Rule.into(), ErrorCode::Changed, ASKERS),
        (
            SecretError::NotStarted(failure()),
            ErrorCode::NotStarted,
            FAULT,
        ),
        (VaultError::Lost.into(), ErrorCode::VaultLost, FAULT),
        (VaultError::Locked.into(), ErrorCode::VaultLocked, FAULT),
        (VaultError::Refused.into(), ErrorCode::VaultRefused, FAULT),
        (
            VaultError::Damaged(version).into(),
            ErrorCode::VaultDamaged,
            FAULT,
        ),
        (
            VaultError::Unavailable(failure()).into(),
            ErrorCode::VaultUnavailable,
            FAULT,
        ),
        (
            JournalUnavailable(failure()).into(),
            ErrorCode::JournalUnavailable,
            FAULT,
        ),
        (
            SecretError::Output(OutputStoreError::Absent),
            ErrorCode::UnknownOutput,
            ASKERS,
        ),
        (
            SecretError::Output(OutputStoreError::Unreadable),
            ErrorCode::UnreadableOutput,
            FAULT,
        ),
        (
            SecretError::Output(OutputStoreError::Unavailable(failure())),
            ErrorCode::Internal,
            FAULT,
        ),
        (
            WindowUnavailable.into(),
            ErrorCode::PersonUnavailable,
            FAULT,
        ),
        (RandomUnavailable.into(), ErrorCode::Internal, FAULT),
    ];
    for (error, code, fault) in rows {
        let told = problem(&error);
        assert_eq!(told.code, code, "{error:?}");
        assert!(!told.message.is_empty(), "{error:?}");
        assert!(!told.message.contains(INSIDE), "{error:?}");
        assert_eq!(is_fault(&error), fault, "{error:?}");
    }
}

/// The person has to find that file and move it away: until then nothing runs.
#[test]
fn a_journal_that_grew_too_large_is_told_with_its_path_and_no_other_failure_is() {
    let path = PathBuf::from("/home/me/journal/1.jsonl");
    let told = |error: HostError| problem(&JournalUnavailable(Box::new(error)).into()).message;
    let too_large = told(HostError::Refused {
        path: path.clone(),
        fault: Fault::TooMuch,
    });
    assert!(
        too_large.contains("/home/me/journal/1.jsonl"),
        "{too_large}"
    );
    assert!(too_large.contains("move"), "{too_large}");
    let others = [
        HostError::Refused {
            path: path.clone(),
            fault: Fault::OtherOwner,
        },
        HostError::Io {
            path,
            source: io::Error::other(INSIDE),
        },
    ];
    for error in others {
        let message = told(error);
        assert!(!message.contains("/home/me"), "{message}");
    }
}

/// An entry of some length, told from the others by its time.
fn entry(second: usize, names: usize) -> JournalEntry {
    let secrets: BTreeSet<_> = (0..names)
        .map(|index| SecretName::parse(&format!("{index:0>60}")).unwrap())
        .collect();
    JournalEntry {
        at: OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(i64::try_from(second).unwrap()),
        event: JournalEvent::RuleRevoked {
            key: OperationKey::from_bytes([1; 32]),
            secrets,
        },
    }
}

#[test]
fn a_long_journal_is_told_by_its_newest_entries_and_how_many_are_left_out() {
    let chain = ChainState::Torn { line: 2 };
    // Each takes some 63 kB, so that they are more than a message and one more would not be.
    let entries: Vec<_> = (0..300).map(|second| entry(second, 1000)).collect();
    let told = newest(JournalReading {
        entries: entries.clone(),
        chain,
    });

    let length = serde_json::to_vec(&told).unwrap().len();
    let one = serde_json::to_vec(&entries[0]).unwrap().len();
    assert!(length <= MAX_MESSAGE_BYTES);
    assert!(length + 2 * one > MAX_MESSAGE_BYTES, "{length}");
    let left_out = entries.len() - told.entries.len();
    assert_eq!(told.entries, entries[left_out..]);
    assert_eq!(told.left_out, left_out as u64);
    assert_eq!(told.chain, chain);

    let short = newest(JournalReading {
        entries: entries[..2].to_vec(),
        chain,
    });
    assert_eq!((short.entries.len(), short.left_out), (2, 0));
}

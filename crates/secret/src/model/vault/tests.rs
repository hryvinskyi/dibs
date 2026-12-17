use time::OffsetDateTime;

use crate::model::testing::{Sample, first, mappings, secret};
use crate::model::*;

fn empty() -> VaultDocument {
    VaultDocument::new(
        VaultId::from_bytes([1; 16]),
        JournalKey::from_bytes([2; 32]),
        OutputKey::from_bytes([3; 32]),
    )
}

fn value(text: &str) -> SecretValue {
    SecretValue::parse(text).unwrap()
}

/// A document with one value and one exact rule.
fn usual() -> VaultDocument {
    empty()
        .with_secret(
            secret("api-token"),
            value("made-up value"),
            OutputKey::from_bytes([3; 32]),
        )
        .with_rule(Sample::usual().rule())
}

#[test]
fn a_document_is_read_back_as_it_was_written() {
    let loosened = Rule::of(
        &Sample::usual().with(|s| s.fixed = first(1)).bind(),
        Permissions {
            delivery: Delivery::Environment,
            output: Output::Returned,
        },
        OffsetDateTime::from_unix_timestamp_nanos(1_767_315_845_000_000_006).unwrap(),
    );
    for document in [empty(), usual(), usual().with_rule(loosened)] {
        assert_eq!(VaultDocument::decode(&document.encode()), Ok(document));
    }
}

/// A later build must read what this one wrote. The value was computed from the documented encoding
/// by another program.
#[test]
fn a_known_document_is_written_as_vaults_are_stored() {
    let bytes = usual().encode();
    assert_eq!(bytes.len(), 467);
    assert_eq!(
        Digest::of(&bytes).to_string(),
        "3e68ac6c427e202fa2c9d45cc6bfcc316a692c4a719bbc6878288d402dfab253"
    );
}

#[test]
fn a_damaged_document_is_an_error_wherever_the_damage_is() {
    let bytes = usual().encode();
    for length in 0..bytes.len() {
        assert!(
            VaultDocument::decode(&bytes[..length]).is_err(),
            "cut at {length}"
        );
    }
    for at in 0..bytes.len() {
        let mut damaged = bytes.to_vec();
        damaged[at] ^= 1;
        assert!(VaultDocument::decode(&damaged).is_err(), "changed at {at}");
    }
    let longer = [bytes.as_slice(), b"\0"].concat();
    assert_eq!(
        VaultDocument::decode(&longer),
        Err(VaultFormatError::Damaged)
    );
}

#[test]
fn a_document_of_another_version_is_told_apart_from_a_damaged_one() {
    let mut bytes = usual().encode().to_vec();
    bytes[19] = 2;
    assert_eq!(
        VaultDocument::decode(&bytes),
        Err(VaultFormatError::UnknownVersion { version: 2 })
    );
}

/// A whole document, its check included, that no build writes: a planted one is made by a program
/// that can compute the check.
#[test]
fn a_well_formed_document_that_contradicts_itself_is_damaged() {
    let rule = Sample::usual().with(|s| s.fixed = first(2)).rule();
    let bytes = empty().with_rule(rule).encode();
    // The count of fixed arguments is the first number 2 that follows the mark of a free rule.
    let mark = [&[1_u8][..], &2_u64.to_be_bytes()].concat();
    let at = bytes
        .windows(mark.len())
        .position(|window| window == mark)
        .unwrap()
        + mark.len()
        - 1;
    for count in [0, 1, 3] {
        let mut body = bytes[..bytes.len() - 32].to_vec();
        body[at] = count;
        let check = Digest::of(&body);
        body.extend_from_slice(check.as_bytes());
        assert_eq!(
            VaultDocument::decode(&body),
            Err(VaultFormatError::Damaged),
            "{count} arguments fixed of the two described"
        );
    }
}

#[test]
fn a_value_set_ends_every_rule_that_names_it_and_takes_a_fresh_output_key() {
    let other = Sample::usual().with(|s| s.mappings = vec![("PASS", "other-password")]);
    let fresh = OutputKey::from_bytes([9; 32]);
    let rows = [
        ("a value replaced", "api-token", vec![other.rule().key()]),
        (
            "a first value over a rule that was already there",
            "deploy-password",
            vec![other.rule().key()],
        ),
    ];
    let before = usual().with_rule(other.rule());
    for (what, name, left) in rows {
        let after = before
            .clone()
            .with_secret(secret(name), value("new"), fresh.clone());
        let keys: Vec<_> = after.rules().iter().map(Rule::key).collect();
        assert_eq!(keys, left, "{what}");
        assert_eq!(after.output_key(), &fresh, "{what}");
        assert_eq!(after.value(&secret(name)), Some(&value("new")), "{what}");
    }

    let unnamed = before
        .clone()
        .with_secret(secret("unrelated"), value("new"), fresh.clone());
    assert_eq!(unnamed.rules(), before.rules());
    assert_eq!(unnamed.output_key(), &fresh);
    assert_eq!(
        unnamed.value(&secret("api-token")),
        before.value(&secret("api-token"))
    );
}

#[test]
fn a_run_gets_the_value_of_each_variable_or_the_name_that_is_missing() {
    let document = usual();
    let values = document
        .values_for(&mappings(&[("B", "api-token"), ("A", "api-token")]))
        .unwrap();
    let got: Vec<_> = values
        .iter()
        .map(|v| (v.variable.as_str(), v.secret.as_str(), v.value.expose()))
        .collect();
    assert_eq!(
        got,
        [
            ("A", "api-token", "made-up value"),
            ("B", "api-token", "made-up value")
        ]
    );
    assert_eq!(
        document.values_for(&mappings(&[("A", "api-token"), ("B", "other")])),
        Err(UnknownSecret(secret("other")))
    );
}

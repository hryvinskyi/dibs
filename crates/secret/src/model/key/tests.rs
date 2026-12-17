use crate::model::testing::{Sample, first};
use crate::model::*;

/// A row: what is changed, and the change.
type Change = (&'static str, fn(&mut Sample));

#[test]
fn an_exact_rule_covers_the_same_operation_and_none_that_differs_in_any_part() {
    let usual = Sample::usual();
    let rule = usual.rule();
    assert!(rule.covers(&usual.bind()), "nothing differs");

    let changes: [Change; 18] = [
        ("the program's path", |s| {
            s.program.0 = "/opt/tools/other.sh"
        }),
        ("the program's content", |s| s.program.1 = "another script"),
        ("the interpreter's path", |s| {
            s.interpreter = Some((("/usr/bin/bash", "bash"), Some("-e")));
        }),
        ("the interpreter's content", |s| {
            s.interpreter = Some((("/bin/bash", "another bash"), Some("-e")));
        }),
        ("the interpreter's argument", |s| {
            s.interpreter = Some((("/bin/bash", "bash"), Some("-x")));
        }),
        ("no argument for the interpreter", |s| {
            s.interpreter = Some((("/bin/bash", "bash"), None));
        }),
        ("no interpreter", |s| s.interpreter = None),
        ("an argument's text", |s| s.arguments[0].0 = "--source"),
        ("another text that leads to the same file", |s| {
            s.arguments[1].0 = "--force";
        }),
        ("the path of an argument's file", |s| {
            s.arguments[1].1 = Some(("/work/widgets/linked.conf", "hosts"));
        }),
        ("the content of an argument's file", |s| {
            s.arguments[1].1 = Some(("/work/widgets/hosts.conf", "other hosts"));
        }),
        ("an argument that names a file no more", |s| {
            s.arguments[1].1 = None;
        }),
        ("the folder", |s| s.folder = "/work/gadgets"),
        ("a variable's name", |s| s.mappings[0].0 = "OTHER_TOKEN"),
        ("a secret's name", |s| s.mappings[0].1 = "other-token"),
        ("a bound file's path", |s| s.bound[0].0 = "/etc/other.conf"),
        ("a bound file's content", |s| s.bound[0].1 = "changed"),
        ("whether more arguments may follow", |s| s.fixed = first(2)),
    ];
    for (what, change) in changes {
        assert!(!rule.covers(&usual.with(change).bind()), "{what}");
    }
}

#[test]
fn a_rule_with_leading_arguments_fixed_lets_only_the_later_ones_differ() {
    let usual = Sample::usual().with(|s| s.fixed = first(1));
    let rule = usual.rule();

    let free: [Change; 3] = [
        ("another later argument", |s| {
            s.arguments[1].0 = "other.conf"
        }),
        ("more of them", |s| s.arguments.push(("--verbose", None))),
        ("none of them", |s| s.arguments.truncate(1)),
    ];
    for (what, change) in free {
        assert!(rule.covers(&usual.with(change).bind()), "{what}");
    }

    let fixed = usual.with(|s| s.arguments[0].0 = "--source");
    assert!(!rule.covers(&fixed.bind()), "a fixed argument");
}

#[test]
fn the_order_in_which_secrets_and_files_are_named_is_no_part_of_an_operation() {
    let usual = Sample::usual().with(|s| s.bound.push(("/etc/second.conf", "second")));
    let reordered = usual.with(|s| {
        s.mappings.reverse();
        s.bound.reverse();
    });
    assert!(usual.rule().covers(&reordered.bind()));
}

#[test]
fn parts_divided_otherwise_have_another_key() {
    let given = |arguments: &[&'static str]| {
        Sample::usual()
            .with(|s| s.arguments = arguments.iter().map(|text| (*text, None)).collect())
            .bind()
            .key()
    };
    assert_ne!(given(&["a b"]), given(&["a", "b"]));
    assert_ne!(given(&["a"]), given(&["a", ""]));

    // Nothing but their lengths tells where a variable's name ends and its secret's begins.
    let mapped = |variable, secret| {
        Sample::usual()
            .with(|s| s.mappings = vec![(variable, secret)])
            .bind()
            .key()
    };
    assert_ne!(mapped("Pa", "b"), mapped("P", "ab"));
}

/// Rules are stored under their keys, so a key made by this build must be the one an earlier build
/// made. The value was computed from the documented encoding by another program.
#[test]
fn the_key_of_a_known_operation_is_the_one_rules_are_stored_under() {
    assert_eq!(
        Sample::usual().bind().key().to_string(),
        "b197a06de66ac0a2780da3fe67a07fb55b8811fc14318b80b32e05cc1ac3f58a"
    );
}

#[test]
fn a_key_is_read_back_from_its_text_and_from_no_other_spelling() {
    let key = Sample::usual().bind().key();
    let text = key.to_string();
    assert_eq!(OperationKey::parse(&text), Ok(key));
    for refused in [&text[1..], &format!("{text}0"), &text.to_uppercase()] {
        assert!(OperationKey::parse(refused).is_err(), "{refused}");
    }
}

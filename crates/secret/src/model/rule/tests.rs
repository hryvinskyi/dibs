use time::OffsetDateTime;

use crate::model::testing::{Sample, first, path, secret};
use crate::model::*;

fn rules(samples: &[&Sample]) -> Authority {
    samples.iter().fold(Authority::default(), |rules, sample| {
        rules.with(sample.rule())
    })
}

fn shapes(rules: &Authority, request: &Sample) -> Vec<Fixed> {
    rules
        .candidates(&request.request())
        .into_iter()
        .map(|rule| rule.shape().fixed)
        .collect()
}

/// Of two that fix as many, the stricter one is tried first whatever their keys, so it is looked at
/// with several files. Where nothing else is left to tell two apart, their keys do.
#[test]
fn candidates_come_exact_first_then_by_how_many_arguments_they_fix_and_files_they_bind() {
    let exact = Sample::usual();
    let one = exact.with(|s| s.fixed = first(1));
    let two = exact.with(|s| s.fixed = first(2));
    for also in ["/etc/a.conf", "/etc/b.conf", "/etc/c.conf", "/etc/d.conf"] {
        let more = exact.with(|s| s.bound.push((also, "")));
        let free = more.with(|s| s.fixed = first(1));
        let saved = rules(&[&one, &exact, &free, &two, &more]);
        let found: Vec<_> = saved
            .candidates(&exact.request())
            .into_iter()
            .map(|rule| (rule.shape().fixed, rule.shape().bound.len()))
            .collect();
        let order = [
            (Fixed::All, 2),
            (Fixed::All, 1),
            (first(2), 1),
            (first(1), 2),
            (first(1), 1),
        ];
        assert_eq!(found, order, "{also}");
    }

    let other = exact.with(|s| s.program.1 = "another deploy script");
    let saved = rules(&[&exact, &other]);
    let keys = |rules: Vec<&Rule>| rules.into_iter().map(Rule::key).collect::<Vec<_>>();
    let mut sorted = [exact.rule().key(), other.rule().key()];
    sorted.sort();
    assert_eq!(keys(saved.candidates(&exact.request())), sorted);
}

#[test]
fn a_rule_is_a_candidate_only_for_a_request_it_could_cover() {
    let exact = Sample::usual();
    let two = exact.with(|s| s.fixed = first(2));
    let saved = rules(&[&exact, &two]);
    let both = vec![Fixed::All, first(2)];

    /// A row: what the request differs in, the difference, and the rules left to try.
    type Row = (&'static str, fn(&mut Sample), Vec<Fixed>);
    let rows: [Row; 7] = [
        (
            "a file the rule binds is not named",
            |s| s.bound.clear(),
            both.clone(),
        ),
        (
            "the file named is another",
            |s| s.bound[0].0 = "/etc/other.conf",
            vec![],
        ),
        (
            "a file more is named",
            |s| s.bound.push(("/etc/other.conf", "")),
            vec![],
        ),
        (
            "another secret",
            |s| s.mappings[0].1 = "other-token",
            vec![],
        ),
        ("a secret less", |s| s.mappings.truncate(1), vec![]),
        ("an argument less", |s| s.arguments.truncate(1), vec![]),
        (
            "an argument more",
            |s| s.arguments.push(("--verbose", None)),
            vec![first(2)],
        ),
    ];
    for (what, change, left) in rows {
        assert_eq!(shapes(&saved, &exact.with(change)), left, "{what}");
    }
}

#[test]
fn a_rule_saved_again_replaces_the_one_under_its_key() {
    let usual = Sample::usual();
    let returned = Permissions {
        output: Output::Returned,
        ..Permissions::default()
    };
    let again = Rule::of(&usual.bind(), returned, OffsetDateTime::UNIX_EPOCH);
    let saved = rules(&[&usual]).with(again.clone());
    assert_eq!(saved.iter().collect::<Vec<_>>(), [&again]);
}

#[test]
fn ending_a_rule_or_the_rules_of_a_secret_leaves_the_others() {
    let usual = Sample::usual();
    let other = usual.with(|s| s.mappings = vec![("PASS", "deploy-password")]);
    let saved = rules(&[&usual, &other]);
    let left = |rules: Authority| rules.iter().map(Rule::key).collect::<Vec<_>>();

    assert_eq!(
        left(saved.clone().without(usual.rule().key())),
        [other.rule().key()]
    );
    assert_eq!(
        left(saved.clone().without_secret(&secret("api-token"))),
        [other.rule().key()]
    );
    assert!(left(saved.without_secret(&secret("deploy-password"))).is_empty());
}

/// The rule binds what the binder found, not what the request called it: a link followed at the
/// approval is looked up by its target ever after.
#[test]
fn a_rule_keeps_the_real_paths_of_its_bound_files() {
    let usual = Sample::usual();
    let mut found = usual.found();
    found.bound[0].real_path = path("/private/etc/tool.conf");
    let bound = BoundUse::new(&usual.request(), Fixed::All, found).unwrap();
    let rule = Rule::of(&bound, Permissions::default(), OffsetDateTime::UNIX_EPOCH);
    assert!(
        rule.shape()
            .bound
            .iter()
            .eq([&path("/private/etc/tool.conf")])
    );
}

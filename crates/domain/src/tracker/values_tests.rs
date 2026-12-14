//! The values a tracker action carries: the repositories, the columns, the comment bodies and the
//! markers that let a retry find what already landed.

use crate::handle::Handle;
use crate::ids::{ItemId, NoteId};
use crate::item::{Evidence, EvidenceDigest, ExternalRef, Summary};
use crate::tracker::{
    ColumnName, CommentBody, CommentKey, CommentMarker, IssueBody, IssueNumber, TrackerRepo,
    TrackerValueError, issue_marker, issue_number,
};

fn reference(text: &str) -> ExternalRef {
    ExternalRef::parse(text).unwrap()
}

#[test]
fn a_column_named_done_is_refused_whatever_its_case() {
    for text in ["Done", "DONE"] {
        assert_eq!(
            ColumnName::parse(text),
            Err(TrackerValueError::DoneColumn),
            "{text}"
        );
    }
    assert_eq!(
        ColumnName::parse("Done soon").unwrap().as_str(),
        "Done soon"
    );
}

#[test]
fn a_column_or_field_name_is_1_to_100_characters_without_control_characters_or_outer_spaces() {
    let hundred = "c".repeat(100);
    assert!(ColumnName::parse(&hundred).is_ok());
    for text in [
        String::new(),
        "c".repeat(101),
        " In review".to_owned(),
        "In\treview".to_owned(),
    ] {
        assert_eq!(
            ColumnName::parse(&text),
            Err(TrackerValueError::Name),
            "{text:?}"
        );
    }
}

#[test]
fn a_comment_body_holds_at_most_60000_bytes_and_is_never_empty() {
    assert!(CommentBody::parse(&"é".repeat(30_000)).is_ok());
    assert_eq!(
        CommentBody::parse(&format!("{}x", "é".repeat(30_000))),
        Err(TrackerValueError::CommentBody)
    );
    assert_eq!(
        CommentBody::parse("  \n"),
        Err(TrackerValueError::CommentBody)
    );
}

#[test]
fn an_evidence_comment_names_its_giver_on_its_first_line_and_keeps_the_longest_evidence_whole() {
    let alice = Handle::parse("alice").unwrap();
    let longest = Evidence::parse(&"v".repeat(Evidence::LONGEST_BYTES)).unwrap();
    let body = CommentBody::evidence(&alice, &longest);
    let (first, rest) = body.as_str().split_once('\n').unwrap();
    assert!(first.contains("alice"), "{first}");
    assert!(rest.ends_with(longest.as_str()));
    assert!(body.as_str().len() < 65_536 - 200);
}

#[test]
fn a_repository_is_owner_slash_name_kept_in_lower_case() {
    assert_eq!(
        TrackerRepo::parse("Acme/Widgets").unwrap().as_str(),
        "acme/widgets"
    );
    for text in [
        "acme",
        "acme/",
        "/widgets",
        "acme/widgets/extra",
        "acme/wid gets",
    ] {
        assert_eq!(
            TrackerRepo::parse(text),
            Err(TrackerValueError::Repo),
            "{text}"
        );
    }
}

#[test]
fn a_repository_names_the_references_of_its_own_issues_only() {
    let widgets = TrackerRepo::parse("acme/widgets").unwrap();
    let rows = [
        ("gh:acme/widgets#4", true),
        ("gh:acme/widgets-old#4", false),
        ("gh:acme/gadgets#4", false),
        ("jira:acme/widgets#4", false),
    ];
    for (text, named) in rows {
        let reference = reference(text);
        assert_eq!(widgets.names(&reference), named, "{text}");
        assert_eq!(
            reference
                .to_string()
                .starts_with(&widgets.reference_prefix()),
            named,
            "the prefix a store filters by agrees for {text}"
        );
    }
    assert_eq!(
        widgets.issue(IssueNumber::new(42).unwrap()),
        reference("gh:acme/widgets#42")
    );
    assert_eq!(IssueNumber::new(0), Err(TrackerValueError::IssueNumber));
}

#[test]
fn the_markers_name_the_item_and_what_was_posted_in_one_form_each() {
    let digest = EvidenceDigest::parse(&"a".repeat(64)).unwrap();
    assert_eq!(issue_marker(ItemId(12)), "<!-- yw item 12 -->");
    assert_eq!(
        CommentMarker::note(ItemId(12), NoteId(5)).as_str(),
        "<!-- yw item 12 note 5 -->"
    );
    assert_eq!(
        CommentMarker::evidence(ItemId(12), &digest).as_str(),
        format!("<!-- yw item 12 evidence {} -->", "a".repeat(64))
    );
    assert_eq!(
        CommentMarker::close(ItemId(12)).as_str(),
        "<!-- yw item 12 close -->"
    );
    assert!(!issue_marker(ItemId(12)).contains(&issue_marker(ItemId(1))));
    assert!(
        !CommentMarker::close(ItemId(12))
            .as_str()
            .contains(&issue_marker(ItemId(12)))
    );
}

#[test]
fn a_comments_key_is_1_to_100_characters_of_letters_digits_and_a_few_signs() {
    let rows = [
        ("release-2026.12.5/reply:42#1", true),
        (&*"k".repeat(100), true),
        (&*"k".repeat(101), false),
        ("", false),
        ("a-->b", false),
    ];
    for (text, ok) in rows {
        assert_eq!(CommentKey::parse(text).is_ok(), ok, "{text:?}");
    }
    assert_eq!(
        CommentKey::parse("a-->b"),
        Err(TrackerValueError::CommentKey)
    );
}

#[test]
fn a_keyed_comments_marker_names_its_key_and_reads_back_as_a_marker() {
    let key = CommentKey::parse("release-7").unwrap();
    let marker = CommentMarker::keyed(&key);
    assert_eq!(marker.as_str(), "<!-- yw comment release-7 -->");
    assert_eq!(CommentMarker::parse(marker.as_str()), Ok(marker));
}

#[test]
fn an_items_issue_says_what_the_item_is_about_and_ends_with_its_marker() {
    let summary = Summary::parse("Totals round down on refunds").unwrap();
    assert_eq!(
        IssueBody::of_summary(&summary).marked(ItemId(12)),
        "Totals round down on refunds\n\n<!-- yw item 12 -->"
    );
    assert_eq!(
        IssueBody::of_summary(&Summary::parse("").unwrap()).marked(ItemId(12)),
        "<!-- yw item 12 -->"
    );
}

#[test]
fn the_number_of_an_issue_is_read_from_its_reference_and_another_scheme_names_none() {
    assert_eq!(
        issue_number(&reference("gh:acme/widgets#41")),
        Some(IssueNumber::new(41).unwrap())
    );
    assert_eq!(issue_number(&reference("jira:WID-41")), None);
}

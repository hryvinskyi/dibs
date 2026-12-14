//! The `[tracker]` settings: the board, the repositories issues go to, the member the tracker is
//! read as, when items are published, the columns and fields the board is written with, and when
//! an issue closes.

use crate::handle::Handle;
use crate::hot_rule::HotRuleRegistry;
use crate::item::Severity;
use crate::settings::{
    BoardOwnerType, CloseOn, ProjectSettings, PublishWhen, SettingsDocument, SettingsError,
};
use crate::testing::{document, settings};
use crate::tracker::TrackerRepo;

/// A project of three repositories, two on GitHub, with `tracker` as its `[tracker]` table.
fn project(tracker: &str) -> String {
    format!(
        r#"{{"repos":[{{"id":"widgets","remote":"https://github.com/acme/widgets"}},
                     {{"id":"gadgets","remote":"git@github.com:Acme/Gadgets.git"}},
                     {{"id":"docs","remote":"https://example.com/acme/docs"}}],
            "tracker":{tracker}}}"#
    )
}

/// A `[tracker]` table with every required key, and `extra` keys after them.
fn table(extra: &str) -> String {
    format!(
        r#"{{"kind":"github","board":{{"owner":"acme","number":3,"owner_type":"organization"}},
            "repos":["acme/widgets","acme/gadgets"],"default_repo":"acme/gadgets",
            "reader":"alice"{extra}}}"#
    )
}

fn parse(json: &str) -> Result<ProjectSettings, SettingsError> {
    ProjectSettings::parse(&document(json), &HotRuleRegistry::standard())
}

#[test]
fn a_full_tracker_table_is_read_and_written_back_as_it_parses() {
    let parsed = settings(&project(&table(
        r#","publish":{"when":"always","min_severity":"S2"},
           "columns":{"published":"Todo","claimed":"In progress","in_review":"Code review",
                      "ready_for_qa":"Ready for QA"},
           "fields":{"severity":"Severity","module":"Module","environment":"Environment",
                     "work_type":"Type"},
           "close":{"on":"evidence"}"#,
    )));
    let tracker = parsed.tracker().unwrap();
    assert_eq!(tracker.board().owner.as_str(), "acme");
    assert_eq!(tracker.board().number, 3);
    assert_eq!(tracker.board().owner_type, BoardOwnerType::Organization);
    let repos: Vec<&str> = tracker.repos().iter().map(|r| r.repo.as_str()).collect();
    assert_eq!(repos, ["acme/widgets", "acme/gadgets"]);
    assert_eq!(tracker.repos()[1].id.as_str(), "gadgets");
    assert_eq!(
        tracker.default_repo(),
        &TrackerRepo::parse("acme/gadgets").unwrap()
    );
    assert_eq!(tracker.reader(), &Handle::parse("alice").unwrap());
    assert_eq!(tracker.publish().when, PublishWhen::Always);
    assert_eq!(tracker.publish().min_severity, Severity::S2);
    assert_eq!(
        tracker.columns().ready_for_qa.as_ref().map(|c| c.as_str()),
        Some("Ready for QA")
    );
    assert_eq!(
        tracker.fields().work_type.as_ref().map(|f| f.as_str()),
        Some("Type")
    );
    assert_eq!(tracker.close_on(), CloseOn::Evidence);
    let again = parse_document(&parsed.to_document());
    assert_eq!(again, parsed);
}

fn parse_document(document: &SettingsDocument) -> ProjectSettings {
    ProjectSettings::parse(document, &HotRuleRegistry::standard()).unwrap()
}

#[test]
fn a_tracker_publishes_claimed_or_severe_items_from_s3_and_closes_on_completion_by_default() {
    let parsed = settings(&project(
        r#"{"kind":"github","board":{"owner":"alice","number":1,"owner_type":"user"},
            "repos":["acme/widgets"],"default_repo":"acme/widgets","reader":"alice"}"#,
    ));
    let tracker = parsed.tracker().unwrap();
    assert_eq!(tracker.board().owner_type, BoardOwnerType::User);
    assert_eq!(tracker.publish().when, PublishWhen::ClaimedOrSeverity);
    assert_eq!(tracker.publish().min_severity, Severity::S3);
    assert_eq!(tracker.close_on(), CloseOn::Completion);
    assert_eq!(tracker.columns().claimed, None);
    assert_eq!(tracker.fields().module, None);
    assert_eq!(parse_document(&parsed.to_document()), parsed);
    assert!(settings("{}").tracker().is_none());
}

#[test]
fn a_tracker_table_is_refused_naming_the_key_at_fault() {
    let with = |key: &str, value: &str| {
        let mut json: serde_json::Value = serde_json::from_str(&table("")).unwrap();
        json[key] = serde_json::from_str(value).unwrap();
        project(&json.to_string())
    };
    let rows: Vec<(String, &str)> = vec![
        (
            with("kind", r#""gitlab""#),
            "tracker.kind: 'gitlab' is not a tracker yw writes to; it writes to 'github'",
        ),
        (
            with(
                "board",
                r#"{"owner":"ac me","number":3,"owner_type":"user"}"#,
            ),
            "tracker.board.owner: 'ac me' is not a GitHub account name",
        ),
        (
            with(
                "board",
                r#"{"owner":"acme","number":0,"owner_type":"user"}"#,
            ),
            "tracker.board.number is the board's number, 1 or more",
        ),
        (
            with(
                "board",
                r#"{"owner":"acme","number":3,"owner_type":"team"}"#,
            ),
            "tracker.board.owner_type: 'team' is neither 'organization' nor 'user'",
        ),
        (with("repos", "[]"), "tracker.repos names no repository"),
        (
            with("repos", r#"["acme/other"]"#),
            "tracker.repos: 'acme/other' is not a GitHub repository this project lists, written owner/name",
        ),
        (
            with("repos", r#"["acme/docs"]"#),
            "tracker.repos: 'acme/docs' is not a GitHub repository this project lists, written owner/name",
        ),
        (
            with("repos", r#"["acme/widgets","Acme/Widgets"]"#),
            "tracker.repos names 'acme/widgets' twice",
        ),
        (
            with("default_repo", r#""acme/docs""#),
            "tracker.default_repo: 'acme/docs' is not one of tracker.repos",
        ),
        (
            with("reader", r#""Not A Handle""#),
            "tracker.reader: 'Not A Handle' is not a member's handle",
        ),
        (
            with("publish", r#"{"when":"sometimes"}"#),
            "tracker.publish.when: 'sometimes' is neither 'claimed_or_severity' nor 'always'",
        ),
        (
            with("publish", r#"{"min_severity":"S5"}"#),
            "tracker.publish.min_severity: 'S5' is not one of S1, S2, S3, S4",
        ),
        (
            with("columns", r#"{"claimed":"Done"}"#),
            "tracker.columns.claimed: yw never writes the column 'Done'; closing an issue moves its row there",
        ),
        (
            with("columns", r#"{"ready_for_qa":""}"#),
            "tracker.columns.ready_for_qa: '' is not 1 to 100 characters with no control characters and no spaces at either end",
        ),
        (
            with("fields", r#"{"work_type":" Type"}"#),
            "tracker.fields.work_type: ' Type' is not 1 to 100 characters with no control characters and no spaces at either end",
        ),
        (
            with("close", r#"{"on":"merge"}"#),
            "tracker.close.on: 'merge' is neither 'completion' nor 'evidence'",
        ),
    ];
    for (json, message) in rows {
        assert_eq!(parse(&json).unwrap_err().to_string(), message, "{json}");
    }
}

#[test]
fn a_key_no_tracker_table_knows_is_refused_by_its_name() {
    let rows = [
        (table(r#","colour":"red""#), "colour"),
        (
            table("").replace(
                r#""owner_type":"organization""#,
                r#""owner_type":"organization","view":2"#,
            ),
            "view",
        ),
        (table(r#","publish":{"often":true}"#), "often"),
        (table(r#","columns":{"done":"Done"}"#), "done"),
        (table(r#","fields":{"priority":"Priority"}"#), "priority"),
        (table(r#","close":{"when":"evidence"}"#), "when"),
    ];
    for (tracker, key) in rows {
        let error = serde_json::from_str::<SettingsDocument>(&project(&tracker)).unwrap_err();
        assert!(
            error
                .to_string()
                .contains(&format!("unknown field `{key}`")),
            "{key}: {error}"
        );
    }
}

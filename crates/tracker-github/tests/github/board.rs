//! The board: its shape read page by page; a row written with the options the board offers, the
//! names yw writes matched to them, a name that fits none or several refused with what the field
//! offers, the shape kept for an hour and read again on a miss; a pull request's number refused;
//! the rows read with their values; and who last moved a row's status.

use serde_json::{Value, json};

use yw_app::ports::Tracker;
use yw_app::ports::{BoardCatalog, BoardField, TrackerError, TrackerIngest};
use yw_domain::tracker::{AllowanceLeft, BoardFieldName, ColumnName, IssueNumber, RowProjection};

use crate::support::{ALICE, GitHub, at, board, graph, login, repo, token, variable_values};

fn option(id: &str, name: &str) -> Value {
    json!({ "id": id, "name": name })
}

/// The board's fields: its columns, a severity, two modules that begin with `search`, a text field
/// and the title.
fn fields(ready_for_qa: bool) -> Vec<Value> {
    let mut columns = vec![
        option("o_todo", "Todo"),
        option("o_progress", "In progress"),
        option("o_review", "In review (QA)"),
    ];
    if ready_for_qa {
        columns.push(option("o_ready", "Ready for QA"));
    }
    vec![
        json!({ "id": "F_status", "name": "Status", "dataType": "SINGLE_SELECT", "options": columns }),
        json!({ "id": "F_severity", "name": "Severity", "dataType": "SINGLE_SELECT",
                "options": [option("s1", "S1"), option("s2", "S2")] }),
        json!({ "id": "F_module", "name": "Module", "dataType": "SINGLE_SELECT",
                "options": [option("m_billing", "billing"), option("m_ui", "search-ui"), option("m_api", "search-api")] }),
        json!({ "id": "F_notes", "name": "Notes", "dataType": "TEXT" }),
        json!({ "id": "F_title", "name": "Title", "dataType": "TITLE" }),
    ]
}

fn catalog_page(nodes: Vec<Value>, next: Option<&str>) -> yw_fake_endpoints::HttpAnswer {
    graph(
        &json!({ "owner": { "projectV2": { "id": "PVT_1", "fields": {
        "pageInfo": { "hasNextPage": next.is_some(), "endCursor": next },
        "nodes": nodes,
    } } } }),
    )
}

fn catalog(ready_for_qa: bool) -> yw_fake_endpoints::HttpAnswer {
    catalog_page(fields(ready_for_qa), None)
}

/// The answers of a write after the catalog: the issue's id, its row, the values written.
fn queue_write(github: &GitHub) {
    github.fake.then_graphql(graph(
        &json!({ "repository": { "issue": { "id": "I_7" } } }),
    ));
    github.fake.then_graphql(graph(
        &json!({ "addProjectV2ItemById": { "item": { "id": "PVTI_7" } } }),
    ));
    github.fake.then_graphql(graph(
        &json!({ "f0": { "projectV2Item": { "id": "PVTI_7" } } }),
    ));
}

fn row(column: &str, fields: &[(&str, Option<&str>)]) -> RowProjection {
    RowProjection {
        column: Some(ColumnName::parse(column).unwrap()),
        fields: fields
            .iter()
            .map(|(name, value)| {
                (
                    BoardFieldName::parse(name).unwrap(),
                    value.map(str::to_owned),
                )
            })
            .collect(),
    }
}

fn is_catalog(request: &Value) -> bool {
    request["query"].as_str().unwrap().contains("fields(")
}

fn is_mutation(request: &Value) -> bool {
    request["query"]
        .as_str()
        .unwrap()
        .trim_start()
        .starts_with("mutation")
}

#[tokio::test]
async fn the_shape_is_read_over_every_page_of_fields() {
    let github = GitHub::new();
    let all = fields(true);
    github
        .fake
        .then_graphql(catalog_page(all[..2].to_vec(), Some("c1")));
    github
        .fake
        .then_graphql(catalog_page(all[2..].to_vec(), None));
    let shape = github.tracker.board(&token(ALICE), &board()).await.unwrap();
    let names: Vec<&str> = shape
        .fields
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    assert_eq!(names, ["Status", "Severity", "Module", "Notes", "Title"]);
    assert_eq!(
        shape.fields[2],
        BoardField {
            name: "Module".to_owned(),
            options: vec![
                "billing".to_owned(),
                "search-ui".to_owned(),
                "search-api".to_owned()
            ],
        }
    );
    let asked = github.graph_requests();
    assert_eq!(asked[0]["variables"]["owner"], "acme");
    assert_eq!(asked[0]["variables"]["number"], 3);
    assert_eq!(asked[1]["variables"]["cursor"], "c1");
}

#[tokio::test]
async fn a_row_is_written_with_the_options_its_names_stand_for_and_an_empty_field_cleared() {
    let github = GitHub::new();
    github.fake.then_graphql(catalog(true));
    queue_write(&github);
    github
        .tracker
        .set_fields(
            &token(ALICE),
            &board(),
            &at(7),
            &row(
                "in review",
                &[
                    ("Severity", Some("S2")),
                    ("Notes", Some("see logs")),
                    ("Module", None),
                ],
            ),
        )
        .await
        .unwrap();
    let asked = github.graph_requests();
    let added = &asked[2];
    assert_eq!(added["variables"]["content"], "I_7");
    assert_eq!(added["variables"]["project"], "PVT_1");
    let written = asked.last().unwrap();
    assert!(is_mutation(written));
    let values = variable_values(written);
    for wanted in [
        "PVTI_7",
        "F_status",
        "o_review",
        "F_severity",
        "s2",
        "F_notes",
        "see logs",
        "F_module",
    ] {
        assert!(
            values.iter().any(|value| value == wanted),
            "{wanted} in {values:?}"
        );
    }
    assert!(
        written["query"]
            .as_str()
            .unwrap()
            .contains("clearProjectV2ItemFieldValue"),
        "{written}"
    );
}

#[tokio::test]
async fn a_name_the_field_does_not_offer_is_refused_with_its_options_and_nothing_written() {
    let github = GitHub::new();
    github.fake.then_graphql(catalog(true));
    github.fake.then_graphql(catalog(true));
    let refused = github
        .tracker
        .set_fields(&token(ALICE), &board(), &at(7), &row("Blocked", &[]))
        .await;
    let Err(TrackerError::Refused { reason }) = refused else {
        panic!("refused: {refused:?}");
    };
    assert!(reason.contains("Blocked"), "{reason}");
    assert!(
        reason.contains("Todo, In progress, In review (QA), Ready for QA"),
        "{reason}"
    );
    assert!(!github.graph_requests().iter().any(is_mutation));
}

#[tokio::test]
async fn a_name_that_begins_several_options_is_refused_naming_them() {
    let github = GitHub::new();
    github.fake.then_graphql(catalog(true));
    github.fake.then_graphql(catalog(true));
    let refused = github
        .tracker
        .set_fields(
            &token(ALICE),
            &board(),
            &at(7),
            &row("Todo", &[("Module", Some("search"))]),
        )
        .await;
    let Err(TrackerError::Refused { reason }) = refused else {
        panic!("refused: {refused:?}");
    };
    assert!(
        reason.contains("search-ui") && reason.contains("search-api"),
        "{reason}"
    );
    assert!(!github.graph_requests().iter().any(is_mutation));
}

#[tokio::test]
async fn a_name_missing_from_the_kept_shape_reads_the_shape_again() {
    let github = GitHub::new();
    github.fake.then_graphql(catalog(false));
    github.fake.then_graphql(catalog(true));
    queue_write(&github);
    github
        .tracker
        .set_fields(&token(ALICE), &board(), &at(7), &row("Ready for QA", &[]))
        .await
        .unwrap();
    let written = github.graph_requests().last().cloned().unwrap();
    assert!(
        variable_values(&written)
            .iter()
            .any(|value| value == "o_ready")
    );
}

#[tokio::test]
async fn the_shape_is_kept_for_an_hour() {
    let github = GitHub::new();
    github.fake.then_graphql(catalog(true));
    queue_write(&github);
    queue_write(&github);
    let write = || async {
        github
            .tracker
            .set_fields(&token(ALICE), &board(), &at(7), &row("Todo", &[]))
            .await
            .unwrap();
    };
    write().await;
    github.clock.advance(time::Duration::minutes(59));
    write().await;
    assert_eq!(
        github
            .graph_requests()
            .iter()
            .filter(|r| is_catalog(r))
            .count(),
        1
    );
    github.clock.advance(time::Duration::minutes(2));
    github.fake.then_graphql(catalog(true));
    queue_write(&github);
    write().await;
    assert_eq!(
        github
            .graph_requests()
            .iter()
            .filter(|r| is_catalog(r))
            .count(),
        2
    );
}

#[tokio::test]
async fn a_number_that_names_a_pull_request_gets_no_row() {
    let github = GitHub::new();
    github.fake.then_graphql(catalog(true));
    github.fake.then_graphql(yw_fake_endpoints::HttpAnswer::new(
        200,
        &json!({
            "data": { "repository": { "issue": null } },
            "errors": [{ "type": "NOT_FOUND", "path": ["repository", "issue"],
                         "message": "Could not resolve to an Issue with the number of 7." }],
        })
        .to_string(),
    ));
    let refused = github
        .tracker
        .set_fields(&token(ALICE), &board(), &at(7), &row("Todo", &[]))
        .await;
    assert!(
        matches!(refused, Err(TrackerError::Refused { .. })),
        "{refused:?}"
    );
    assert!(!github.graph_requests().iter().any(is_mutation));
}

fn row_node(number: u64, typename: &str, state: &str, values: Vec<Value>) -> Value {
    json!({
        "id": format!("PVTI_{number}"),
        "content": { "__typename": typename, "number": number, "state": state,
                     "repository": { "nameWithOwner": "acme/widgets" } },
        "fieldValues": { "pageInfo": { "hasNextPage": false }, "nodes": values },
    })
}

fn rows_page(nodes: Vec<Value>, next: Option<&str>) -> yw_fake_endpoints::HttpAnswer {
    graph(&json!({ "owner": { "projectV2": { "items": {
        "pageInfo": { "hasNextPage": next.is_some(), "endCursor": next },
        "nodes": nodes,
    } } } }))
}

#[tokio::test]
async fn the_rows_are_read_with_their_values_and_only_issues_are_rows() {
    let github = GitHub::new();
    github.fake.then_graphql(rows_page(
        vec![row_node(
            7,
            "Issue",
            "OPEN",
            vec![
                json!({ "name": "In progress", "field": { "name": "Status" } }),
                json!({ "text": "see logs", "field": { "name": "Notes" } }),
                json!({}),
            ],
        )],
        Some("r1"),
    ));
    github.fake.then_graphql(rows_page(
        vec![
            row_node(9, "Issue", "CLOSED", vec![]),
            row_node(10, "PullRequest", "OPEN", vec![]),
            json!({ "id": "PVTI_draft", "content": { "__typename": "DraftIssue" },
                    "fieldValues": { "pageInfo": { "hasNextPage": false }, "nodes": [] } }),
        ],
        None,
    ));
    let rows = github
        .tracker
        .board_rows(&token(ALICE), &board())
        .await
        .unwrap()
        .value;
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(rows[0].repo, repo());
    assert_eq!(rows[0].number, IssueNumber::new(7).unwrap());
    assert!(!rows[0].closed);
    assert_eq!(rows[0].value("status"), Some("In progress"));
    assert_eq!(rows[0].value("Notes"), Some("see logs"));
    assert_eq!(rows[1].number, IssueNumber::new(9).unwrap());
    assert!(rows[1].closed);
    assert_eq!(rows[1].value("Status"), None);
    assert_eq!(github.graph_requests()[1]["variables"]["cursor"], "r1");
}

fn moved(login: Option<&str>, board: u64) -> Value {
    json!({
        "__typename": "ProjectV2ItemStatusChangedEvent",
        "createdAt": "2026-12-14T09:00:00Z",
        "actor": login.map(|login| json!({ "login": login })),
        "project": { "number": board },
    })
}

fn timeline(nodes: Vec<Value>) -> yw_fake_endpoints::HttpAnswer {
    graph(&json!({ "repository": { "issue": { "timelineItems": { "nodes": nodes } } } }))
}

#[tokio::test]
async fn the_newest_status_change_on_this_board_names_who_moved_the_row() {
    let github = GitHub::new();
    github.fake.then_graphql(timeline(vec![
        moved(Some("alice"), 3),
        moved(Some("bob"), 3),
        moved(Some("carol"), 9),
    ]));
    let actor = github
        .tracker
        .status_actor(&token(ALICE), &board(), &at(7))
        .await
        .unwrap()
        .value;
    assert_eq!(actor, Some(login("bob")));
    let asked = &github.graph_requests()[0];
    assert!(
        asked["query"]
            .as_str()
            .unwrap()
            .contains("PROJECT_V2_ITEM_STATUS_CHANGED_EVENT"),
        "{asked}"
    );
}

#[tokio::test]
async fn no_status_change_or_one_by_a_deleted_account_names_nobody() {
    for nodes in [vec![], vec![moved(None, 3)]] {
        let github = GitHub::new();
        github.fake.then_graphql(timeline(nodes));
        let actor = github
            .tracker
            .status_actor(&token(ALICE), &board(), &at(7))
            .await
            .unwrap()
            .value;
        assert_eq!(actor, None);
    }
}

#[tokio::test]
async fn a_written_row_answers_what_github_said_is_left_of_the_tokens_graph_points() {
    let github = GitHub::new();
    github.fake.then_graphql(catalog(true));
    queue_write(&github);
    let written = github
        .tracker
        .set_fields(&token(ALICE), &board(), &at(7), &row("Todo", &[]))
        .await
        .unwrap();
    assert_eq!(written.allowance.graphql.remaining, Some(4999));
    assert_eq!(written.allowance.rest, AllowanceLeft::UNSAID);
}

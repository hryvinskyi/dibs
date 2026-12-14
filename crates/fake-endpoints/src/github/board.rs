//! The stand-in's boards, answered as GitHub's graph interface answers the queries yw sends: a
//! board's fields and their options, an issue's node id, adding an issue to a board, setting or
//! clearing a row's values, the rows with their values, and an issue's status changes (none).

use serde_json::{Value, json};

use super::{GitHubIssue, State, User};
use crate::http::HttpAnswer;

/// A board the stand-in keeps.
#[derive(Debug, Clone)]
pub(super) struct FakeBoard {
    owner: String,
    number: u64,
    fields: Vec<(String, Vec<String>)>,
}

/// One value a write set on a row, or cleared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardWrite {
    /// The login whose token wrote it.
    pub login: String,
    /// The field's name.
    pub field: String,
    /// The value's name, or `None` when the write cleared it.
    pub value: Option<String>,
}

/// A row of a board, as the stand-in keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubBoardRow {
    /// The owner of its board.
    pub owner: String,
    /// The number of its board.
    pub board: u64,
    /// Its issue's repository, `owner/name` in lower case.
    pub repo: String,
    /// Its issue's number.
    pub number: u64,
    /// Its values, `(field, value)`, in the order the fields were first set.
    pub values: Vec<(String, String)>,
    /// Every value written on it, oldest first.
    pub writes: Vec<BoardWrite>,
}

impl FakeBoard {
    pub(super) fn new(owner: &str, number: u64, fields: &[(&str, &[&str])]) -> Self {
        Self {
            owner: owner.to_ascii_lowercase(),
            number,
            fields: fields
                .iter()
                .map(|(name, options)| {
                    (
                        (*name).to_owned(),
                        options.iter().map(|option| (*option).to_owned()).collect(),
                    )
                })
                .collect(),
        }
    }

    fn project_id(&self) -> String {
        format!("PVT_{}_{}", self.owner, self.number)
    }
}

/// The answer the stand-in's boards give to a request of the graph interface, when it names an
/// operation they know.
pub(super) fn answer(state: &mut State, user: &User, body: &Value) -> Option<HttpAnswer> {
    let query = body
        .get("query")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let variables = body.get("variables").cloned().unwrap_or(Value::Null);
    let operation = query
        .split_whitespace()
        .nth(1)
        .and_then(|name| name.split('(').next())
        .unwrap_or_default();
    let data = match operation {
        "BoardCatalog" => catalog(state, &variables),
        "IssueId" => issue_id(state, &variables),
        "AddRow" => add_row(state, &variables),
        "SetRow" => return Some(set_row(state, user, &variables)),
        "BoardRows" => rows(state, &variables),
        "StatusActor" => json!({"repository": {"issue": {"timelineItems": {"nodes": []}}}}),
        _ => return None,
    };
    Some(HttpAnswer::new(200, &json!({ "data": data }).to_string()))
}

fn text(variables: &Value, name: &str) -> String {
    variables
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn number(variables: &Value, name: &str) -> u64 {
    variables.get(name).and_then(Value::as_u64).unwrap_or(0)
}

fn board_of<'a>(state: &'a State, variables: &Value) -> Option<&'a FakeBoard> {
    let owner = text(variables, "owner").to_ascii_lowercase();
    let wanted = number(variables, "number");
    state
        .boards
        .iter()
        .find(|board| board.owner == owner && board.number == wanted)
}

fn catalog(state: &State, variables: &Value) -> Value {
    let Some(board) = board_of(state, variables) else {
        return json!({"owner": {"projectV2": null}});
    };
    let nodes: Vec<Value> = board
        .fields
        .iter()
        .enumerate()
        .map(|(at, (name, options))| {
            let options: Vec<Value> = options
                .iter()
                .enumerate()
                .map(|(index, option)| json!({"id": format!("O{at}_{index}"), "name": option}))
                .collect();
            json!({
                "id": format!("F{at}"),
                "name": name,
                "dataType": if options.is_empty() { "TEXT" } else { "SINGLE_SELECT" },
                "options": options,
            })
        })
        .collect();
    json!({"owner": {"projectV2": {
        "id": board.project_id(),
        "fields": {"pageInfo": {"hasNextPage": false, "endCursor": null}, "nodes": nodes},
    }}})
}

fn issue_of<'a>(issues: &'a [GitHubIssue], repo: &str, number: u64) -> Option<&'a GitHubIssue> {
    issues
        .iter()
        .find(|issue| issue.repo == repo && issue.number == number && !issue.pull_request)
}

fn issue_id(state: &State, variables: &Value) -> Value {
    let repo =
        format!("{}/{}", text(variables, "owner"), text(variables, "name")).to_ascii_lowercase();
    let found = issue_of(&state.issues, &repo, number(variables, "number"))
        .map(|issue| json!({"id": format!("I:{}#{}", issue.repo, issue.number)}));
    json!({"repository": {"issue": found}})
}

/// The issue a node id the stand-in handed out names.
fn named_issue(id: &str) -> Option<(String, u64)> {
    let (repo, number) = id.strip_prefix("I:")?.rsplit_once('#')?;
    Some((repo.to_owned(), number.parse().ok()?))
}

fn add_row(state: &mut State, variables: &Value) -> Value {
    let project = text(variables, "project");
    let Some(board) = state
        .boards
        .iter()
        .find(|board| board.project_id() == project)
        .cloned()
    else {
        return json!({"addProjectV2ItemById": null});
    };
    let Some((repo, number)) = named_issue(&text(variables, "content")) else {
        return json!({"addProjectV2ItemById": null});
    };
    let known = state.rows.iter().any(|row| {
        row.owner == board.owner
            && row.board == board.number
            && row.repo == repo
            && row.number == number
    });
    if !known {
        state.rows.push(GitHubBoardRow {
            owner: board.owner.clone(),
            board: board.number,
            repo: repo.clone(),
            number,
            values: Vec::new(),
            writes: Vec::new(),
        });
    }
    json!({"addProjectV2ItemById": {"item": {"id": format!("PVTI:{project}:{repo}#{number}")}}})
}

fn refused(message: &str) -> HttpAnswer {
    HttpAnswer::new(
        200,
        &json!({"data": null, "errors": [{"type": "NOT_FOUND", "message": message}]}).to_string(),
    )
}

fn set_row(state: &mut State, user: &User, variables: &Value) -> HttpAnswer {
    let item = text(variables, "item");
    let Some((project, issue)) = item
        .strip_prefix("PVTI:")
        .and_then(|rest| rest.split_once(':'))
    else {
        return refused("no such row");
    };
    let Some((repo, number)) = named_issue(&format!("I:{issue}")) else {
        return refused("no such row");
    };
    let Some(board) = state
        .boards
        .iter()
        .find(|board| board.project_id() == project)
        .cloned()
    else {
        return refused("no such board");
    };
    let mut written = Vec::new();
    for at in 0.. {
        let Some(field) = variables.get(format!("field{at}")).and_then(Value::as_str) else {
            break;
        };
        let Some((name, options)) = field
            .strip_prefix('F')
            .and_then(|index| index.parse::<usize>().ok())
            .and_then(|index| board.fields.get(index))
        else {
            return refused("no such field");
        };
        let value =
            if let Some(option) = variables.get(format!("option{at}")).and_then(Value::as_str) {
                let chosen = option
                    .rsplit_once('_')
                    .and_then(|(_, index)| index.parse::<usize>().ok())
                    .and_then(|index| options.get(index));
                match chosen {
                    Some(chosen) => Some(chosen.clone()),
                    None => return refused("no such option"),
                }
            } else {
                variables
                    .get(format!("text{at}"))
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            };
        written.push((name.clone(), value));
    }
    let Some(row) = state.rows.iter_mut().find(|row| {
        row.owner == board.owner
            && row.board == board.number
            && row.repo == repo
            && row.number == number
    }) else {
        return refused("no such row");
    };
    for (field, value) in written {
        row.values.retain(|(known, _)| *known != field);
        if let Some(value) = &value {
            row.values.push((field.clone(), value.clone()));
        }
        row.writes.push(BoardWrite {
            login: user.login.clone(),
            field,
            value,
        });
    }
    HttpAnswer::new(
        200,
        &json!({"data": {"f0": {"projectV2Item": {"id": item}}}}).to_string(),
    )
}

fn rows(state: &State, variables: &Value) -> Value {
    let Some(board) = board_of(state, variables) else {
        return json!({"owner": {"projectV2": null}});
    };
    let nodes: Vec<Value> = state
        .rows
        .iter()
        .filter(|row| row.owner == board.owner && row.board == board.number)
        .map(|row| {
            let open = state
                .issues
                .iter()
                .find(|issue| issue.repo == row.repo && issue.number == row.number)
                .is_none_or(|issue| issue.state == "open");
            let values: Vec<Value> = row
                .values
                .iter()
                .map(|(field, value)| json!({"name": value, "field": {"name": field}}))
                .collect();
            json!({
                "content": {
                    "__typename": "Issue",
                    "number": row.number,
                    "state": if open { "OPEN" } else { "CLOSED" },
                    "repository": {"nameWithOwner": row.repo},
                },
                "fieldValues": {"pageInfo": {"hasNextPage": false}, "nodes": values},
            })
        })
        .collect();
    json!({"owner": {"projectV2": {"items": {
        "pageInfo": {"hasNextPage": false, "endCursor": null},
        "nodes": nodes,
    }}}})
}

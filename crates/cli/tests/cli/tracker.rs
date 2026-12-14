//! `yw tracker token` and `yw publish` against the real server router, its GitHub a stand-in: a
//! member stores the token piped to standard input, sees its status, and clears it; an admin sees
//! every member's; an agent's tool shows and clears it; a member publishes an item from the command
//! line and through the agent's tool.

use crate::mcp::Mcp;
use crate::support::{API_REMOTE, Setup, json, status, text};

const BOB_TOKEN: &str = "ghp_SwMFLZDefrESQedUStPKRCsTyQwbDwkNhFdn";
const ALICE_TOKEN: &str = "ghp_tpYlSXpfKtHFvUCsMehGAkWvjFAcQeWJKYuv";

#[test]
fn a_member_stores_the_token_piped_in_sees_its_login_and_scopes_and_clears_it() {
    let setup = Setup::with_tracker();
    setup
        .server
        .accept_tracker_token(BOB_TOKEN, "bob-gh", Some(&["repo", "project"]))
        .unwrap();
    let dir = setup.elsewhere();
    let bob = |args: &[&str]| {
        let mut command = setup.yw(&setup.bob, &dir);
        command.args(args);
        command
    };

    let set = bob(&["tracker", "token", "set"])
        .write_stdin(format!("{BOB_TOKEN}\n"))
        .output()
        .unwrap();
    assert_eq!(status(&set), 0);
    assert!(
        text(&set.stdout).contains("bob-gh"),
        "{}",
        text(&set.stdout)
    );

    let shown = bob(&["tracker", "token", "status"]).output().unwrap();
    assert_eq!(status(&shown), 0);
    let shown_text = text(&shown.stdout);
    assert!(
        shown_text.contains("bob-gh") && shown_text.contains("repo, project"),
        "{shown_text}"
    );
    let as_json = json(
        &bob(&["--json", "tracker", "token", "status"])
            .output()
            .unwrap(),
    );
    assert_eq!(as_json["state"], "usable", "{as_json}");

    let all = setup
        .yw(&setup.alice, &dir)
        .args(["tracker", "token", "status", "--all"])
        .output()
        .unwrap();
    assert_eq!(status(&all), 0);
    assert!(
        text(&all.stdout).contains("bob: bob-gh"),
        "{}",
        text(&all.stdout)
    );

    let cleared = bob(&["tracker", "token", "clear"]).output().unwrap();
    assert_eq!(status(&cleared), 0);
    let after = text(
        &bob(&["tracker", "token", "status"])
            .output()
            .unwrap()
            .stdout,
    );
    assert!(after.contains("No GitHub token"), "{after}");

    for output in [&set, &shown, &all, &cleared] {
        for stream in [&output.stdout, &output.stderr] {
            assert!(!text(stream).contains(BOB_TOKEN));
        }
    }
}

#[test]
fn the_agents_tool_shows_and_clears_the_members_token_and_never_carries_it() {
    let setup = Setup::with_tracker();
    setup
        .server
        .accept_tracker_token(BOB_TOKEN, "bob-gh", Some(&["repo", "project"]))
        .unwrap();
    let api = setup.checkout("api", Some("api"), API_REMOTE);
    let set = setup
        .yw(&setup.bob, &api)
        .args(["tracker", "token", "set"])
        .write_stdin(BOB_TOKEN)
        .output()
        .unwrap();
    assert_eq!(status(&set), 0);
    let mut mcp = Mcp::start(&setup, "bob", &api);

    let shown = mcp.tool("yw_tracker_token", serde_json::json!({"action": "status"}));
    assert!(!shown.is_error, "{}", shown.text);
    assert_eq!(shown.structured["state"], "usable", "{}", shown.structured);
    assert_eq!(shown.structured["login"], "bob-gh");

    let cleared = mcp.tool("yw_tracker_token", serde_json::json!({"action": "clear"}));
    assert_eq!(
        cleared.structured["removed"], true,
        "{}",
        cleared.structured
    );
    let after = mcp.tool("yw_tracker_token", serde_json::json!({"action": "status"}));
    assert_eq!(after.structured["state"], "none", "{}", after.structured);

    for reply in [&shown, &cleared, &after] {
        assert!(!reply.text.contains(BOB_TOKEN));
    }
}

#[test]
fn a_member_publishes_an_item_from_the_command_line_and_through_the_agents_tool() {
    let setup = Setup::with_tracker();
    let api = setup.checkout("api", Some("api"), API_REMOTE);
    for (who, token, login) in [
        (&setup.alice, ALICE_TOKEN, "alice-gh"),
        (&setup.bob, BOB_TOKEN, "bob-gh"),
    ] {
        setup
            .server
            .accept_tracker_token(token, login, Some(&["repo", "project"]))
            .unwrap();
        setup.server.tracker_signs_in(token, login);
        let set = setup
            .yw(who, &api)
            .args(["tracker", "token", "set"])
            .write_stdin(token)
            .output()
            .unwrap();
        assert_eq!(status(&set), 0, "{}", text(&set.stderr));
    }
    let mut settings = yw_test_server::two_repositories();
    settings["tracker"] = serde_json::json!({
        "kind": "github",
        "board": {"owner": "acme", "number": 1, "owner_type": "organization"},
        "repos": ["acme/api"],
        "default_repo": "acme/api",
        "reader": "alice",
    });
    setup.server.settings(&setup.alice, settings).unwrap();
    let bob = |args: &[&str]| setup.yw(&setup.bob, &api).args(args).output().unwrap();
    let new = |title: &str| {
        let created = bob(&["new", title, "--json"]);
        assert_eq!(status(&created), 0, "{}", text(&created.stderr));
        json(&created)["item"]["id"].as_u64().unwrap().to_string()
    };

    let first = new("Typo in the footer");
    let published = bob(&["publish", &first]);
    assert_eq!(status(&published), 0, "{}", text(&published.stderr));
    assert!(
        text(&published.stdout).contains("gh:acme/api#1"),
        "{}",
        text(&published.stdout)
    );

    let second = new("Footer links");
    let mut mcp = Mcp::start(&setup, "bob", &api);
    let tool = mcp.tool("yw_publish", serde_json::json!({"key": second}));
    assert!(!tool.is_error, "{}", tool.text);
    assert_eq!(
        tool.structured["issue"]["ref"], "gh:acme/api#2",
        "{}",
        tool.structured
    );

    let waiting = new("Footer colour");
    let ids = |page: &serde_json::Value| -> Vec<String> {
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["id"].as_u64().unwrap().to_string())
            .collect()
    };
    let listed = bob(&["items", "--published", "--json"]);
    assert_eq!(status(&listed), 0, "{}", text(&listed.stderr));
    assert_eq!(ids(&json(&listed)), [first, second]);
    let unpublished = mcp.tool("yw_items", serde_json::json!({"published": false}));
    assert!(!unpublished.is_error, "{}", unpublished.text);
    assert_eq!(ids(&unpublished.structured), [waiting]);
}

#[test]
fn a_member_sees_where_the_trackers_writes_stand_and_an_admin_retries_or_cancels_one_by_its_id() {
    let setup = Setup::with_tracker();
    let api = setup.checkout("api", Some("api"), API_REMOTE);
    let off = setup
        .yw(&setup.bob, &api)
        .args(["tracker", "status"])
        .output()
        .unwrap();
    assert_ne!(status(&off), 0);
    assert!(
        text(&off.stderr).contains("no tracker"),
        "{}",
        text(&off.stderr)
    );
    setup
        .server
        .accept_tracker_token(ALICE_TOKEN, "alice-gh", Some(&["repo", "project"]))
        .unwrap();
    setup.server.tracker_signs_in(ALICE_TOKEN, "alice-gh");
    let set = setup
        .yw(&setup.alice, &api)
        .args(["tracker", "token", "set"])
        .write_stdin(ALICE_TOKEN)
        .output()
        .unwrap();
    assert_eq!(status(&set), 0, "{}", text(&set.stderr));
    let mut settings = yw_test_server::two_repositories();
    settings["tracker"] = serde_json::json!({
        "kind": "github",
        "board": {"owner": "acme", "number": 1, "owner_type": "organization"},
        "repos": ["acme/api"],
        "default_repo": "acme/api",
        "reader": "alice",
    });
    setup.server.settings(&setup.alice, settings).unwrap();
    let alice = |args: &[&str]| setup.yw(&setup.alice, &api).args(args).output().unwrap();
    let created = alice(&["new", "Typo in the footer", "--json"]);
    let item = json(&created)["item"]["id"].as_u64().unwrap().to_string();
    assert_eq!(status(&alice(&["publish", &item])), 0);

    let shown = alice(&["--json", "tracker", "status"]);
    assert_eq!(status(&shown), 0, "{}", text(&shown.stderr));
    assert_eq!(
        json(&shown)["actions"]["queued"],
        1,
        "{}",
        text(&shown.stdout)
    );
    let as_text = alice(&["tracker", "status"]);
    assert!(
        text(&as_text.stdout).contains("queued: 1"),
        "{}",
        text(&as_text.stdout)
    );
    for verb in ["retry", "cancel"] {
        let missing = alice(&["tracker", verb, "999"]);
        assert_ne!(status(&missing), 0);
        assert!(
            text(&missing.stderr).contains("999"),
            "{verb}: {}",
            text(&missing.stderr)
        );
    }

    let mut mcp = Mcp::start(&setup, "bob", &api);
    let tool = mcp.tool("yw_tracker", serde_json::json!({"action": "status"}));
    assert!(!tool.is_error, "{}", tool.text);
    assert_eq!(
        tool.structured["actions"]["queued"], 1,
        "{}",
        tool.structured
    );
}

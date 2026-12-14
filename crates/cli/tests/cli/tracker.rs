//! `yw tracker token` against the real server router, its GitHub a stand-in: a member stores the
//! token piped to standard input, sees its status, and clears it; an admin sees every member's; an
//! agent's tool shows and clears it.

use crate::mcp::Mcp;
use crate::support::{API_REMOTE, Setup, json, status, text};

const BOB_TOKEN: &str = "ghp_SwMFLZDefrESQedUStPKRCsTyQwbDwkNhFdn";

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

//! `dibs notify` against the real server router with the Slack, Telegram and mail stand-ins of
//! `TestServer::with_channels`: a member lists their channels, sets one, confirms it with the
//! code that reached it, and removes it.

use dibs_domain::notify::CODE_ALPHABET;
use dibs_test_server::BOT_NAME;

use crate::support::{Setup, json, status, text};

/// The one confirmation code a text of dibs carries: a word of ten letters and digits of the code
/// alphabet.
pub(crate) fn code_in(text: &str) -> String {
    let codes: Vec<&str> = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| word.len() == 10 && word.bytes().all(|byte| CODE_ALPHABET.contains(&byte)))
        .collect();
    assert_eq!(codes.len(), 1, "{text}");
    codes[0].to_owned()
}

#[test]
fn a_member_sets_an_email_channel_confirms_it_with_the_mailed_code_and_removes_it() {
    let setup = Setup::with_channels();
    let dir = setup.elsewhere();
    let run = |args: &[&str]| setup.dibs(&setup.alice, &dir).args(args).output().unwrap();

    let before = run(&["notify"]);
    assert_eq!(status(&before), 0, "{}", text(&before.stderr));
    let shown = text(&before.stdout);
    for line in ["slack: not set", "telegram: not set", "email: not set"] {
        assert!(shown.contains(line), "{shown}");
    }

    let set = run(&["notify", "email", "alice@example.com"]);
    assert_eq!(status(&set), 0, "{}", text(&set.stderr));
    assert_eq!(
        text(&set.stdout).trim_end(),
        "A code was sent to alice@example.com. Run `dibs notify confirm <code>` within 15 minutes."
    );
    let mails = setup.server.mails();
    assert_eq!(mails.len(), 1, "the code is the only mail");
    let code = code_in(&mails[0].data);

    let waiting = text(&run(&["notify"]).stdout);
    assert!(
        waiting.contains("email: waiting for its code (alice@example.com)"),
        "{waiting}"
    );

    let wrong = run(&["notify", "confirm", "AAAAAAAAAA"]);
    assert_eq!(status(&wrong), 1, "a wrong code is a refusal");
    assert!(
        text(&wrong.stderr).contains("That code is wrong; tries left: 4."),
        "the server's sentence is printed: {}",
        text(&wrong.stderr)
    );

    let confirmed = run(&["notify", "confirm", &code]);
    assert_eq!(status(&confirmed), 0, "{}", text(&confirmed.stderr));
    assert_eq!(
        text(&confirmed.stdout).trim_end(),
        "Your email channel is confirmed."
    );
    let after = text(&run(&["notify"]).stdout);
    assert!(
        after.contains("email: confirmed (alice@example.com)"),
        "{after}"
    );

    let removed = run(&["notify", "off", "email"]);
    assert_eq!(status(&removed), 0, "{}", text(&removed.stderr));
    assert_eq!(
        text(&removed.stdout).trim_end(),
        "Your email channel is removed."
    );
    let gone = text(&run(&["notify"]).stdout);
    assert!(gone.contains("email: not set"), "{gone}");
}

#[test]
fn a_member_links_telegram_by_sending_the_bot_the_code_dibs_names() {
    let setup = Setup::with_channels();
    let dir = setup.elsewhere();
    let run = |args: &[&str]| setup.dibs(&setup.alice, &dir).args(args).output().unwrap();

    let set = run(&["notify", "telegram"]);
    assert_eq!(status(&set), 0, "{}", text(&set.stderr));
    let said = text(&set.stdout);
    assert!(
        said.starts_with("Send `/start ")
            && said
                .trim_end()
                .ends_with(&format!("` to @{BOT_NAME} in Telegram within 15 minutes.")),
        "{said}"
    );
    let code = code_in(&said);

    setup
        .server
        .telegram_receives(4242, &format!("/start {code}"))
        .unwrap();
    setup.server.take_channel_links().unwrap();

    let listed = text(&run(&["notify"]).stdout);
    assert!(listed.contains("telegram: confirmed (4242)"), "{listed}");
}

#[test]
fn a_slack_channel_is_set_and_confirmed_and_removed_with_json_answers() {
    let setup = Setup::with_channels();
    let dir = setup.elsewhere();
    let run = |args: &[&str]| setup.dibs(&setup.alice, &dir).args(args).output().unwrap();

    let set = run(&["notify", "slack", "U0ALICE01", "--json"]);
    assert_eq!(status(&set), 0, "{}", text(&set.stderr));
    assert_eq!(json(&set)["state"], "pending");
    let sent = setup.server.slack_sent();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0, "U0ALICE01");
    let code = code_in(&sent[0].1);

    let confirmed = run(&["notify", "confirm", &code, "--json"]);
    assert_eq!(status(&confirmed), 0, "{}", text(&confirmed.stderr));
    assert_eq!(
        json(&confirmed),
        serde_json::json!({"kind": "slack", "state": "confirmed"})
    );

    let listed = json(&run(&["notify", "--json"]));
    let slack = listed["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|channel| channel["kind"] == "slack")
        .unwrap();
    assert_eq!(slack["state"], "confirmed");
    assert_eq!(slack["address"], "U0ALICE01");

    let removed = run(&["notify", "off", "slack", "--json"]);
    assert_eq!(status(&removed), 0, "{}", text(&removed.stderr));
    assert_eq!(
        json(&removed),
        serde_json::json!({"kind": "slack", "state": "none"})
    );
}

#[test]
fn a_server_without_channels_lists_none_and_refuses_to_set_one() {
    let setup = Setup::new();
    let dir = setup.elsewhere();
    let run = |args: &[&str]| setup.dibs(&setup.alice, &dir).args(args).output().unwrap();

    let list = run(&["notify"]);
    assert_eq!(status(&list), 0, "{}", text(&list.stderr));
    assert_eq!(
        text(&list.stdout).trim_end(),
        "This server offers no channel to tell you through."
    );
    let set = run(&["notify", "email", "alice@example.com"]);
    assert_eq!(status(&set), 1);
    assert!(
        text(&set.stderr).contains("This server cannot tell you through that kind of channel"),
        "{}",
        text(&set.stderr)
    );
}

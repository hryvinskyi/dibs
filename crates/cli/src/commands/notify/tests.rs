use dibs_client::api::{NotifyChannel, SetChannelAnswer};
use time::OffsetDateTime;

use super::{channel_line, set_text};

fn channel(kind: &str, offered: bool, state: &str, address: Option<&str>) -> NotifyChannel {
    NotifyChannel {
        kind: kind.to_owned(),
        offered,
        address: address.map(str::to_owned),
        state: state.to_owned(),
        expires_at: None,
    }
}

#[test]
fn each_state_of_a_channel_reads_as_one_line_and_a_broken_one_says_how_to_use_it_again() {
    for (given, line) in [
        (channel("slack", true, "none", None), "slack: not set"),
        (
            channel("email", true, "pending", Some("alice@example.com")),
            "email: waiting for its code (alice@example.com)",
        ),
        (
            channel("telegram", true, "pending", None),
            "telegram: waiting for its code",
        ),
        (
            channel("slack", true, "confirmed", Some("U0ALICE01")),
            "slack: confirmed (U0ALICE01)",
        ),
        (
            channel("email", true, "broken", Some("alice@example.com")),
            "email: broken (alice@example.com); set it again to use it",
        ),
        (
            channel("slack", false, "confirmed", Some("U0ALICE01")),
            "slack: confirmed (U0ALICE01); not offered by this server now",
        ),
    ] {
        assert_eq!(channel_line(&given), line);
    }
}

#[test]
fn a_code_sent_to_an_address_is_asked_for_and_a_telegram_link_names_the_bot_and_the_code_to_send() {
    let answer = |code: Option<&str>, bot: Option<&str>| SetChannelAnswer {
        state: "pending".to_owned(),
        expires_at: OffsetDateTime::UNIX_EPOCH,
        code: code.map(str::to_owned),
        bot: bot.map(str::to_owned),
    };
    assert_eq!(
        set_text(Some("alice@example.com"), &answer(None, None)),
        "A code was sent to alice@example.com. Run `dibs notify confirm <code>` within 15 minutes."
    );
    assert_eq!(
        set_text(None, &answer(Some("K7M2Q9XW4P"), Some("acme_dibs_bot"))),
        "Send `/start K7M2Q9XW4P` to @acme_dibs_bot in Telegram within 15 minutes."
    );
}

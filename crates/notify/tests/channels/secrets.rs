//! What the adapters print of the credentials they hold.

use dibs_notify::{
    EmailSender, Secret, SlackSender, SmtpLogin, SmtpSecurity, SmtpSettings, TelegramBot,
};

const SLACK_TOKEN: &str = "xoxb-0000-made-up-token";
const TELEGRAM_TOKEN: &str = "123456789:AAmadeUpTokenForTestsOnly_abcdefghij";
const PASSWORD: &str = "made-up-smtp-password";

#[test]
fn no_adapter_prints_the_credentials_it_holds() {
    let slack =
        SlackSender::new("https://slack.example.com/api", Secret::new(SLACK_TOKEN)).expect("slack");
    let bot = TelegramBot::new(
        "https://telegram.example.com",
        Secret::new(TELEGRAM_TOKEN),
        "dibs_example_bot".to_owned(),
    )
    .expect("telegram");
    let email = EmailSender::new(SmtpSettings {
        host: "127.0.0.1".to_owned(),
        port: 2525,
        security: SmtpSecurity::None,
        login: Some(SmtpLogin {
            user: "dibs".to_owned(),
            password: Secret::new(PASSWORD),
        }),
        from: "dibs@example.com".to_owned(),
    })
    .expect("email");

    let printed = [
        format!("{:?}", Secret::new(SLACK_TOKEN)),
        format!("{slack:?}"),
        format!("{bot:?}"),
        format!("{:?}", bot.sender()),
        format!("{:?}", bot.inbox()),
        format!("{email:?}"),
    ];

    for text in printed {
        for secret in [SLACK_TOKEN, TELEGRAM_TOKEN, PASSWORD] {
            assert!(!text.contains(secret), "{text}");
        }
        assert!(!text.is_empty());
    }
}

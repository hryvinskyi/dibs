use std::collections::HashMap;

use yw_notify::{SLACK_API, SmtpSecurity, TELEGRAM_API};

use crate::config::{Config, ConfigError};

const SLACK_TOKEN: &str = "slack-made-up-token-for-tests";

/// A bot token with the fewest characters after the colon a token may have.
const TELEGRAM_TOKEN: &str = "123456789:AAmadeUpTokenForTestsOnly_abcd";

const PASSWORD: &str = "made-up-smtp-password";

fn parse(pairs: &[(&str, &str)]) -> Result<Config, ConfigError> {
    let mut map: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    map.insert("YW_DATABASE".to_owned(), "yw.db".to_owned());
    Config::from_lookup(|var| map.get(var).cloned())
}

/// Every channel, with its secrets, and nothing set that has a default.
fn every_channel() -> Vec<(&'static str, &'static str)> {
    vec![
        ("YW_PUBLIC_URL", "https://yw.example.com/"),
        ("YW_SLACK_BOT_TOKEN", SLACK_TOKEN),
        ("YW_TELEGRAM_BOT_TOKEN", TELEGRAM_TOKEN),
        ("YW_TELEGRAM_BOT_NAME", "@acme_yw_bot"),
        ("YW_SMTP_HOST", "smtp.example.com"),
        ("YW_SMTP_USERNAME", "yw@example.com"),
        ("YW_SMTP_PASSWORD", PASSWORD),
        ("YW_SMTP_FROM", "yw <yw@example.com>"),
    ]
}

fn with(
    mut pairs: Vec<(&'static str, &'static str)>,
    more: &[(&'static str, &'static str)],
) -> Vec<(&'static str, &'static str)> {
    pairs.extend_from_slice(more);
    pairs
}

#[test]
fn every_channel_is_read_with_its_defaults() {
    let config = parse(&every_channel()).unwrap();

    let notify = config.notify.unwrap();
    assert_eq!(notify.public_url.as_str(), "https://yw.example.com");
    let slack = notify.slack.unwrap();
    assert_eq!(slack.token.expose(), SLACK_TOKEN);
    assert_eq!(slack.api, SLACK_API);
    let telegram = notify.telegram.unwrap();
    assert_eq!(telegram.token.expose(), TELEGRAM_TOKEN);
    assert_eq!(telegram.name, "acme_yw_bot");
    assert_eq!(telegram.api, TELEGRAM_API);
    let email = notify.email.unwrap();
    assert_eq!(email.host, "smtp.example.com");
    assert_eq!(email.port, 587);
    assert_eq!(email.security, SmtpSecurity::StartTls);
    let login = email.login.unwrap();
    assert_eq!(login.user, "yw@example.com");
    assert_eq!(login.password.expose(), PASSWORD);
    assert_eq!(email.from, "yw <yw@example.com>");
}

#[test]
fn a_public_address_alone_turns_no_channel_on() {
    let config = parse(&[("YW_PUBLIC_URL", "https://yw.example.com")]).unwrap();

    assert_eq!(config.notify, None);
}

#[test]
fn the_debug_text_of_a_configuration_shows_no_token_or_password() {
    let config = parse(&every_channel()).unwrap();

    let text = format!("{config:?}");

    assert!(text.contains("smtp.example.com"), "{text}");
    assert!(text.contains("acme_yw_bot"), "{text}");
    for secret in [SLACK_TOKEN, TELEGRAM_TOKEN, PASSWORD] {
        assert!(!text.contains(secret), "{secret} in {text}");
    }
}

#[test]
fn a_channel_without_the_public_address_is_refused_naming_it() {
    let channels: &[&[(&str, &str)]] = &[
        &[("YW_SLACK_BOT_TOKEN", SLACK_TOKEN)],
        &[
            ("YW_TELEGRAM_BOT_TOKEN", TELEGRAM_TOKEN),
            ("YW_TELEGRAM_BOT_NAME", "acme_yw_bot"),
        ],
        &[
            ("YW_SMTP_HOST", "smtp.example.com"),
            ("YW_SMTP_FROM", "yw@example.com"),
        ],
    ];
    for pairs in channels {
        let error = parse(pairs).unwrap_err();
        assert!(
            matches!(
                error,
                ConfigError::Missing {
                    var: "YW_PUBLIC_URL",
                    ..
                }
            ),
            "{pairs:?}: {error}"
        );
    }
}

#[test]
fn http_is_refused_for_a_public_address_off_this_machine() {
    let error = parse(&[
        ("YW_PUBLIC_URL", "http://yw.example.com"),
        ("YW_SLACK_BOT_TOKEN", SLACK_TOKEN),
    ])
    .unwrap_err();

    assert!(
        matches!(
            error,
            ConfigError::Invalid {
                var: "YW_PUBLIC_URL",
                ..
            }
        ),
        "{error}"
    );
}

#[test]
fn mail_without_protection_is_kept_to_this_machine() {
    for host in ["localhost", "127.0.0.1", "::1"] {
        let config = parse(&[
            ("YW_PUBLIC_URL", "https://yw.example.com"),
            ("YW_SMTP_HOST", host),
            ("YW_SMTP_SECURITY", "none"),
            ("YW_SMTP_FROM", "yw@example.com"),
        ])
        .unwrap();
        let email = config.notify.unwrap().email.unwrap();
        assert_eq!(email.security, SmtpSecurity::None, "{host}");
    }
    let error = parse(&[
        ("YW_PUBLIC_URL", "https://yw.example.com"),
        ("YW_SMTP_HOST", "smtp.example.com"),
        ("YW_SMTP_SECURITY", "none"),
        ("YW_SMTP_FROM", "yw@example.com"),
    ])
    .unwrap_err();
    assert!(
        matches!(
            error,
            ConfigError::Invalid {
                var: "YW_SMTP_SECURITY",
                ..
            }
        ),
        "{error}"
    );
}

#[test]
fn the_mail_port_and_protection_are_read() {
    let mail = [
        ("YW_PUBLIC_URL", "https://yw.example.com"),
        ("YW_SMTP_HOST", "smtp.example.com"),
        ("YW_SMTP_FROM", "yw@example.com"),
    ];
    let accepted: &[(&str, &str, u16, SmtpSecurity)] = &[
        ("465", "tls", 465, SmtpSecurity::Tls),
        ("587", "StartTLS", 587, SmtpSecurity::StartTls),
    ];
    for (port, security, want_port, want_security) in accepted {
        let config = parse(&with(
            mail.to_vec(),
            &[("YW_SMTP_PORT", port), ("YW_SMTP_SECURITY", security)],
        ))
        .unwrap();
        let email = config.notify.unwrap().email.unwrap();
        assert_eq!(email.port, *want_port, "{port}");
        assert_eq!(email.security, *want_security, "{security}");
    }
    let refused: &[(&str, &str)] = &[
        ("YW_SMTP_PORT", "0"),
        ("YW_SMTP_PORT", "65536"),
        ("YW_SMTP_SECURITY", "ssl"),
    ];
    for (var, value) in refused {
        let error = parse(&with(mail.to_vec(), &[(var, value)])).unwrap_err();
        assert!(
            error
                .to_string()
                .starts_with(&format!("{var} is not valid")),
            "{var}={value}: {error}"
        );
    }
}

#[test]
fn the_settings_that_come_together_are_refused_alone() {
    let public = ("YW_PUBLIC_URL", "https://yw.example.com");
    let cases: &[(&[(&str, &str)], &str)] = &[
        (
            &[("YW_TELEGRAM_BOT_TOKEN", TELEGRAM_TOKEN)],
            "YW_TELEGRAM_BOT_NAME",
        ),
        (
            &[("YW_TELEGRAM_BOT_NAME", "acme_yw_bot")],
            "YW_TELEGRAM_BOT_TOKEN",
        ),
        (
            &[
                ("YW_SMTP_HOST", "smtp.example.com"),
                ("YW_SMTP_FROM", "yw@example.com"),
                ("YW_SMTP_USERNAME", "yw"),
            ],
            "YW_SMTP_PASSWORD",
        ),
        (
            &[
                ("YW_SMTP_HOST", "smtp.example.com"),
                ("YW_SMTP_FROM", "yw@example.com"),
                ("YW_SMTP_PASSWORD", PASSWORD),
            ],
            "YW_SMTP_USERNAME",
        ),
        (&[("YW_SMTP_HOST", "smtp.example.com")], "YW_SMTP_FROM"),
        (&[("YW_SMTP_PORT", "587")], "YW_SMTP_HOST"),
        (&[("YW_SMTP_SECURITY", "tls")], "YW_SMTP_HOST"),
        (&[("YW_SMTP_USERNAME", "yw")], "YW_SMTP_HOST"),
        (&[("YW_SMTP_PASSWORD", PASSWORD)], "YW_SMTP_HOST"),
        (&[("YW_SMTP_FROM", "yw@example.com")], "YW_SMTP_HOST"),
    ];
    for (pairs, var) in cases {
        let error = parse(&with(vec![public], pairs)).unwrap_err();
        assert!(
            error.to_string().starts_with(&format!("{var} is not set")),
            "{pairs:?}: {error}"
        );
        assert!(!error.to_string().contains(PASSWORD), "{error}");
    }
}

#[test]
fn a_telegram_token_that_is_not_a_bot_token_is_refused_without_being_quoted() {
    let tokens = [
        "123456789:AAmadeUpTokenForTestsOnly/abcd",
        "123456789:AAmadeUpTokenForTestsOnly_abc",
        "bot12345:AAmadeUpTokenForTestsOnly_abcd",
        ":AAmadeUpTokenForTestsOnly_abcd",
        "AAmadeUpTokenForTestsOnly_abcd",
    ];
    for token in tokens {
        let error = parse(&[
            ("YW_PUBLIC_URL", "https://yw.example.com"),
            ("YW_TELEGRAM_BOT_TOKEN", token),
            ("YW_TELEGRAM_BOT_NAME", "acme_yw_bot"),
        ])
        .unwrap_err();
        assert!(
            matches!(
                error,
                ConfigError::Invalid {
                    var: "YW_TELEGRAM_BOT_TOKEN",
                    ..
                }
            ),
            "{token}: {error}"
        );
        assert!(!error.to_string().contains("madeUpToken"), "{error}");
    }
}

#[test]
fn a_bot_name_is_a_telegram_username() {
    let error = parse(&[
        ("YW_PUBLIC_URL", "https://yw.example.com"),
        ("YW_TELEGRAM_BOT_TOKEN", TELEGRAM_TOKEN),
        ("YW_TELEGRAM_BOT_NAME", "acme yw bot"),
    ])
    .unwrap_err();

    assert!(
        matches!(
            error,
            ConfigError::Invalid {
                var: "YW_TELEGRAM_BOT_NAME",
                ..
            }
        ),
        "{error}"
    );
}

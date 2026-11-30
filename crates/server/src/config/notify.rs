//! The outside channels members are told through: the server's one Slack bot, one Telegram bot
//! and one mail account, and the public address every notice links below.
//!
//! A token or a password is kept as a [`Secret`], so the configuration's `Debug` prints `***` for
//! it, and no refusal quotes one: each names the variable and the rule it breaks.

use dibs_app::ports::PublicUrl;
use dibs_notify::{SLACK_API, Secret, SmtpLogin, SmtpSecurity, SmtpSettings, TELEGRAM_API};

use super::ConfigError;

#[cfg(test)]
mod tests;

/// The port mail is sent to when `DIBS_SMTP_PORT` is not set: submission, protected by STARTTLS.
pub const DEFAULT_SMTP_PORT: u16 = 587;

/// The fewest characters a Telegram bot token has after its colon.
const TELEGRAM_SECRET_MIN: usize = 30;

/// The hosts a mail server may be reached on without protection: the machine itself, which
/// nobody can listen in on.
const LOOPBACK_HOSTS: [&str; 3] = ["localhost", "127.0.0.1", "::1"];

/// The variables of a mail account that mean nothing without its host.
const SMTP_NEEDS_HOST: [&str; 5] = [
    "DIBS_SMTP_PORT",
    "DIBS_SMTP_SECURITY",
    "DIBS_SMTP_USERNAME",
    "DIBS_SMTP_PASSWORD",
    "DIBS_SMTP_FROM",
];

/// The channels the server tells members through. There is one only when at least one channel is
/// configured, and then the public address is set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotifyConfig {
    /// The address members open dibs at, which every notice links below (`DIBS_PUBLIC_URL`).
    pub public_url: PublicUrl,
    /// The Slack bot, when there is one.
    pub slack: Option<SlackConfig>,
    /// The Telegram bot, when there is one.
    pub telegram: Option<TelegramConfig>,
    /// The mail account, when there is one (`DIBS_SMTP_*`).
    pub email: Option<SmtpSettings>,
}

/// The server's Slack bot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlackConfig {
    /// Its token (`DIBS_SLACK_BOT_TOKEN`).
    pub token: Secret,
    /// The base address of Slack's Web API: [`SLACK_API`] unless a test points it elsewhere.
    pub api: String,
}

/// The server's Telegram bot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TelegramConfig {
    /// Its token (`DIBS_TELEGRAM_BOT_TOKEN`).
    pub token: Secret,
    /// Its username, without the `@` (`DIBS_TELEGRAM_BOT_NAME`).
    pub name: String,
    /// The base address of Telegram's Bot API: [`TELEGRAM_API`] unless a test points it
    /// elsewhere.
    pub api: String,
}

/// The channels `get` configures, or `None` when it configures none.
pub(super) fn parse_notify(
    get: &impl Fn(&str) -> Option<String>,
) -> Result<Option<NotifyConfig>, ConfigError> {
    let slack = get("DIBS_SLACK_BOT_TOKEN").map(|token| SlackConfig {
        token: Secret::new(token),
        api: SLACK_API.to_owned(),
    });
    let telegram = parse_telegram(get)?;
    let email = parse_smtp(get)?;
    if slack.is_none() && telegram.is_none() && email.is_none() {
        return Ok(None);
    }
    let text = get("DIBS_PUBLIC_URL").ok_or(ConfigError::Missing {
        var: "DIBS_PUBLIC_URL",
        hint: "a notification channel needs the address members open dibs at, such as https://dibs.example.com",
    })?;
    let public_url = PublicUrl::parse(text.trim()).map_err(|error| ConfigError::Invalid {
        var: "DIBS_PUBLIC_URL",
        reason: error.to_string(),
    })?;
    Ok(Some(NotifyConfig {
        public_url,
        slack,
        telegram,
        email,
    }))
}

fn parse_telegram(
    get: &impl Fn(&str) -> Option<String>,
) -> Result<Option<TelegramConfig>, ConfigError> {
    let (token, name) = match (
        get("DIBS_TELEGRAM_BOT_TOKEN"),
        get("DIBS_TELEGRAM_BOT_NAME"),
    ) {
        (None, None) => return Ok(None),
        (Some(_), None) => {
            return Err(ConfigError::Missing {
                var: "DIBS_TELEGRAM_BOT_NAME",
                hint: "with DIBS_TELEGRAM_BOT_TOKEN it is the bot's username, such as acme_dibs_bot",
            });
        }
        (None, Some(_)) => {
            return Err(ConfigError::Missing {
                var: "DIBS_TELEGRAM_BOT_TOKEN",
                hint: "with DIBS_TELEGRAM_BOT_NAME it is the token BotFather gave the bot",
            });
        }
        (Some(token), Some(name)) => (token, name),
    };
    if !is_bot_token(&token) {
        return Err(ConfigError::Invalid {
            var: "DIBS_TELEGRAM_BOT_TOKEN",
            reason: "it is the bot's id, a colon and at least 30 letters, digits, - or _, as BotFather gives it".to_owned(),
        });
    }
    let name = name.trim();
    let name = name.strip_prefix('@').unwrap_or(name);
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(ConfigError::Invalid {
            var: "DIBS_TELEGRAM_BOT_NAME",
            reason: "it is the bot's username: letters, digits and _, such as acme_dibs_bot"
                .to_owned(),
        });
    }
    Ok(Some(TelegramConfig {
        token: Secret::new(token),
        name: name.to_owned(),
        api: TELEGRAM_API.to_owned(),
    }))
}

/// Whether `token` has the form of a Telegram bot token: digits, a colon, and at least
/// [`TELEGRAM_SECRET_MIN`] letters, digits, `-` or `_`. The token is written into the path of
/// every request to the bot, so any other character could change where the request goes.
fn is_bot_token(token: &str) -> bool {
    let Some((id, secret)) = token.split_once(':') else {
        return false;
    };
    !id.is_empty()
        && id.chars().all(|c| c.is_ascii_digit())
        && secret.chars().count() >= TELEGRAM_SECRET_MIN
        && secret
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn parse_smtp(get: &impl Fn(&str) -> Option<String>) -> Result<Option<SmtpSettings>, ConfigError> {
    let Some(host) = get("DIBS_SMTP_HOST").map(|host| host.trim().to_owned()) else {
        if SMTP_NEEDS_HOST.iter().any(|var| get(var).is_some()) {
            return Err(ConfigError::Missing {
                var: "DIBS_SMTP_HOST",
                hint: "the other DIBS_SMTP_* variables need the mail server's host",
            });
        }
        return Ok(None);
    };
    let port = match get("DIBS_SMTP_PORT") {
        None => DEFAULT_SMTP_PORT,
        Some(text) => text
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|port| *port > 0)
            .ok_or_else(|| ConfigError::Invalid {
                var: "DIBS_SMTP_PORT",
                reason: "it is a port from 1 to 65535, such as 587".to_owned(),
            })?,
    };
    let security = parse_security(get("DIBS_SMTP_SECURITY"))?;
    if security == SmtpSecurity::None && !LOOPBACK_HOSTS.contains(&host.as_str()) {
        return Err(ConfigError::Invalid {
            var: "DIBS_SMTP_SECURITY",
            reason: "none is only for a mail server on this machine (localhost, 127.0.0.1 or ::1); use starttls or tls".to_owned(),
        });
    }
    let login = match (get("DIBS_SMTP_USERNAME"), get("DIBS_SMTP_PASSWORD")) {
        (None, None) => None,
        (Some(_), None) => {
            return Err(ConfigError::Missing {
                var: "DIBS_SMTP_PASSWORD",
                hint: "DIBS_SMTP_USERNAME needs the password of its account",
            });
        }
        (None, Some(_)) => {
            return Err(ConfigError::Missing {
                var: "DIBS_SMTP_USERNAME",
                hint: "DIBS_SMTP_PASSWORD needs the user name of its account",
            });
        }
        (Some(user), Some(password)) => Some(SmtpLogin {
            user: user.trim().to_owned(),
            password: Secret::new(password),
        }),
    };
    let from = get("DIBS_SMTP_FROM").ok_or(ConfigError::Missing {
        var: "DIBS_SMTP_FROM",
        hint: "the mails need a sender, such as dibs <dibs@example.com>",
    })?;
    Ok(Some(SmtpSettings {
        host,
        port,
        security,
        login,
        from: from.trim().to_owned(),
    }))
}

fn parse_security(text: Option<String>) -> Result<SmtpSecurity, ConfigError> {
    let Some(text) = text else {
        return Ok(SmtpSecurity::StartTls);
    };
    match text.trim().to_ascii_lowercase().as_str() {
        "starttls" => Ok(SmtpSecurity::StartTls),
        "tls" => Ok(SmtpSecurity::Tls),
        "none" => Ok(SmtpSecurity::None),
        _ => Err(ConfigError::Invalid {
            var: "DIBS_SMTP_SECURITY",
            reason: "it is starttls, tls or none".to_owned(),
        }),
    }
}

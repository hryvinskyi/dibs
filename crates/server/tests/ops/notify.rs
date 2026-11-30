//! The channels the server is configured with, as the use cases get them.

use dibs_app::ports::PublicUrl;
use dibs_domain::notify::ChannelKind;
use dibs_notify::{SLACK_API, Secret, SmtpSecurity, SmtpSettings};
use dibs_server::config::{NotifyConfig, SlackConfig};
use dibs_server::notify::notify_parts;

#[test]
fn slack_and_mail_configured_offer_those_kinds_and_no_inbox() {
    let config = NotifyConfig {
        public_url: PublicUrl::parse("https://dibs.example.com").unwrap(),
        slack: Some(SlackConfig {
            token: Secret::new("slack-made-up-token-for-tests"),
            api: SLACK_API.to_owned(),
        }),
        telegram: None,
        email: Some(SmtpSettings {
            host: "smtp.example.com".to_owned(),
            port: 587,
            security: SmtpSecurity::StartTls,
            login: None,
            from: "dibs <dibs@example.com>".to_owned(),
        }),
    };

    let parts = notify_parts(Some(&config)).unwrap();

    assert_eq!(
        parts.channels.kinds().collect::<Vec<_>>(),
        [ChannelKind::Slack, ChannelKind::Email]
    );
    assert!(parts.link_inbox.is_none());
    assert_eq!(parts.public_url, Some(config.public_url));
}

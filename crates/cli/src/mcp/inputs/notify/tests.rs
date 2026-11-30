use dibs_domain::notify::ChannelKind;
use serde_json::json;

use super::{NotifyInput, NotifyRequest};

fn request(value: serde_json::Value) -> Result<NotifyRequest, String> {
    serde_json::from_value::<NotifyInput>(value)
        .unwrap()
        .request()
        .map_err(|failure| failure.message)
}

#[test]
fn each_action_reads_the_fields_it_needs_and_nothing_else() {
    assert_eq!(request(json!({"action": "list"})), Ok(NotifyRequest::List));
    assert_eq!(
        request(json!({"action": "set", "channel": "slack", "address": " U0ALICE01 "})),
        Ok(NotifyRequest::Set {
            kind: ChannelKind::Slack,
            address: Some("U0ALICE01".to_owned()),
        })
    );
    assert_eq!(
        request(json!({"action": "set", "channel": "telegram"})),
        Ok(NotifyRequest::Set {
            kind: ChannelKind::Telegram,
            address: None,
        })
    );
    assert_eq!(
        request(json!({"action": "confirm", "code": " K7M2Q9XW4P "})),
        Ok(NotifyRequest::Confirm {
            code: "K7M2Q9XW4P".to_owned()
        })
    );
    assert_eq!(
        request(json!({"action": "remove", "channel": "email"})),
        Ok(NotifyRequest::Remove {
            kind: ChannelKind::Email
        })
    );
}

#[test]
fn an_input_that_leaves_out_what_its_action_needs_names_the_field() {
    for (input, field) in [
        (json!({"action": "set"}), "`channel`"),
        (json!({"action": "remove", "channel": "sms"}), "`channel`"),
        (json!({"action": "confirm", "code": "  "}), "`code`"),
        (json!({"action": "subscribe"}), "`action`"),
    ] {
        let failure = request(input.clone()).unwrap_err();
        assert!(failure.starts_with(field), "{input}: {failure}");
    }
}

use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::model::testing::{Sample, first, mappings};
use crate::model::{
    CapturedStream, Ended, JournalKey, OutputKey, ProgramOutput, Redactor, RunId, SecretName,
    SecretValue, StreamEnd, VaultDocument, VaultId,
};

use super::*;

fn read(message: Value) -> Result<Request, serde_json::Error> {
    serde_json::from_slice(&serde_json::to_vec(&message).unwrap())
}

#[test]
fn a_request_to_set_a_secret_has_room_for_its_name_alone() {
    let name = SecretName::parse("api-token").unwrap();
    assert_eq!(
        read(json!({"set": {"name": "api-token"}})).unwrap(),
        Request::Set { name }
    );
    assert!(read(json!({"set": {"name": "api-token", "value": "made-up"}})).is_err());
}

fn run_message() -> Value {
    json!({"run": {
        "use": {
            "program": "deploy",
            "arguments": ["--target"],
            "folder": "/work",
            "mappings": [{"variable": "PASS", "secret": "deploy-password"}],
            "bind": [],
            "asker": null,
        },
        "reason": "release",
        "item": null,
    }})
}

/// What arrives is checked like what is built here: a client of another make is no way around it.
#[test]
fn a_run_that_breaks_a_rule_of_requests_is_not_read() {
    assert!(read(run_message()).is_ok());
    let changes: [(&str, &str, Value); 5] = [
        ("a relative folder", "/run/use/folder", json!("work")),
        ("the first process as asker", "/run/use/asker", json!(1)),
        (
            "too many arguments",
            "/run/use/arguments",
            json!(vec![""; 257]),
        ),
        (
            "a variable given twice",
            "/run/use/mappings",
            json!([
                {"variable": "PASS", "secret": "deploy-password"},
                {"variable": "PASS", "secret": "other"},
            ]),
        ),
        ("no reason", "/run/reason", json!("")),
    ];
    for (what, at, value) in changes {
        let mut message = run_message();
        *message.pointer_mut(at).unwrap() = value;
        assert!(read(message).is_err(), "{what}");
    }
    // What only the person chooses has no place in a request.
    for choice in ["output", "delivery", "fixed"] {
        let mut message = run_message();
        message["run"]["use"][choice] = json!("returned");
        assert!(read(message).is_err(), "{choice}");
    }
}

#[test]
fn output_travels_as_base64_whatever_its_bytes() {
    let rows: [(&[u8], &str); 5] = [
        (b"", ""),
        (b"f", "Zg=="),
        (b"fo", "Zm8="),
        (b"foo", "Zm9v"),
        (b"\xff\xfe\xfb\xef", "//777w=="),
    ];
    for (bytes, text) in rows {
        let output = OutputBytes(bytes.to_vec());
        assert_eq!(serde_json::to_value(&output).unwrap(), json!(text));
        assert_eq!(
            serde_json::from_value::<OutputBytes>(json!(text)).unwrap(),
            output
        );
    }
    for text in ["Zg", "Zg=", "Z===", "Zh==", "Zg==Zg==", "Zm9-", "Zm 9v"] {
        assert!(
            serde_json::from_value::<OutputBytes>(json!(text)).is_err(),
            "{text}"
        );
    }
}

#[test]
fn a_stripped_output_is_returned_with_each_stream_in_its_place() {
    let stream = |bytes: &[u8], end| CapturedStream {
        bytes: Zeroizing::new(bytes.to_vec()),
        end,
    };
    let output = ProgramOutput {
        stdout: stream(b"out", StreamEnd::StillHeld),
        stderr: stream(&b"e".repeat(100), StreamEnd::RoomRanOut),
    };
    let value = SecretValue::parse("made-up").unwrap();
    let name = SecretName::parse("api-token").unwrap();
    let document = VaultDocument::new(
        VaultId::from_bytes([1; 16]),
        JournalKey::from_bytes([2; 32]),
        OutputKey::from_bytes([3; 32]),
    )
    .with_secret(name, value, OutputKey::from_bytes([3; 32]));
    let values = document
        .values_for(&mappings(&[("PASS", "api-token")]))
        .unwrap();
    let returned = ReturnedOutput::from(Redactor::new(&values).strip(&output));
    assert_eq!(returned.stdout.bytes.0, b"out");
    assert_eq!(returned.stdout.end, StreamEnd::StillHeld);
    assert!(returned.stderr.bytes.0.starts_with(b"e"));
    assert_eq!(returned.stderr.end, StreamEnd::RoomRanOut);
}

/// An agent reads from this word whether something is missing, and why.
#[test]
fn each_end_of_a_stream_has_a_word_of_its_own() {
    for (end, word) in [
        (StreamEnd::Whole, "whole"),
        (StreamEnd::RoomRanOut, "room_ran_out"),
        (StreamEnd::StillHeld, "still_held"),
        (StreamEnd::StillWritten, "still_written"),
    ] {
        assert_eq!(serde_json::to_value(end).unwrap(), json!(word));
    }
}

/// The one who asked must not be told that an output waits for the person when there is none.
#[test]
fn a_run_is_answered_with_one_word_for_private_output_and_another_for_lost_output() {
    let stream = json!({"bytes": "", "end": "whole"});
    let returned = json!({"returned": {"stdout": stream.clone(), "stderr": stream}});
    let rows = [
        (RunOutput::Returned(ReturnedOutput::default()), returned),
        (RunOutput::Private, json!("private")),
        (RunOutput::PrivateLost, json!("private_lost")),
    ];
    for (output, text) in rows {
        let answer = RunAnswer {
            run: RunId::from_bytes([1; 8]),
            ended: Ended::Status(3),
            output,
        };
        assert_eq!(
            serde_json::to_value(&answer).unwrap(),
            json!({"run": "0101010101010101", "ended": {"status": 3}, "output": text})
        );
        let read = serde_json::to_vec(&answer).unwrap();
        assert_eq!(serde_json::from_slice::<RunAnswer>(&read).unwrap(), answer);
    }
}

#[test]
fn output_that_does_not_open_has_another_code_than_output_that_is_not_there() {
    let code = |code: ErrorCode| serde_json::to_value(code).unwrap();
    assert_eq!(code(ErrorCode::UnknownOutput), json!("unknown_output"));
    assert_eq!(
        code(ErrorCode::UnreadableOutput),
        json!("unreadable_output")
    );
}

#[test]
fn a_message_is_announced_by_its_length_up_to_the_limit() {
    assert_eq!(header(MAX_MESSAGE_BYTES), Ok([1, 0, 0, 0]));
    assert_eq!(message_length([1, 0, 0, 0]), Ok(MAX_MESSAGE_BYTES));
    assert_eq!(header(MAX_MESSAGE_BYTES + 1), Err(TooLong));
    assert_eq!(message_length([1, 0, 0, 1]), Err(TooLong));
}

#[test]
fn a_rule_is_listed_with_what_it_covers_and_permits() {
    let rule = Sample::usual().with(|s| s.fixed = first(1)).rule();
    let line = serde_json::to_value(RuleLine::saved(&rule)).unwrap();
    assert_eq!(
        line,
        json!({
            "key": rule.key().to_string(),
            "program": "/opt/tools/deploy.sh",
            "arguments": ["--target"],
            "more_may_follow": true,
            "folder": "/work/widgets",
            "bound": ["/etc/tool.conf"],
            "mappings": [
                {"variable": "API_TOKEN", "secret": "api-token"},
                {"variable": "PASS", "secret": "deploy-password"},
            ],
            "permissions": {"delivery": "descriptor", "output": "private"},
            "saved_at": "2027-01-15T08:00:00Z",
            "for_task": null,
        })
    );
}

//! The adapter against hook inputs with the fields Codex 0.177.4 was seen to send, through the
//! conformance kit every adapter passes, and its replies as Codex reads them.

use std::path::PathBuf;

use serde_json::{Value, json};

use yw_agent_host::adapter::HostReply;
use yw_agent_host::conformance::{
    self, EventFixture, Fixtures, ReadReply, ReplyFixture, ReplyReader,
};
use yw_agent_host::event::{AgentKey, HostEvent, SessionKey, Thread, ToolCall};
use yw_agent_host::outcome::GuardOutcome;
use yw_agent_host::text::Text;

use crate::Codex;
use crate::event::EVENTS;

const SESSION: &str = "01a27f50-270c-7d01-b8ef-b2ea282c188a";
const AGENT: &str = "01a27f50-27c7-7ac3-b639-04aa46c70baf";

/// A hook input as Codex writes it: the common fields, the event's name and `extra`.
fn hook_input(event: &str, extra: &Value) -> Vec<u8> {
    let mut value = json!({
        "session_id": SESSION,
        "transcript_path": null,
        "cwd": "/work/api",
        "hook_event_name": event,
        "model": "a-model",
        "permission_mode": "default",
    });
    if let (Some(fields), Some(more)) = (value.as_object_mut(), extra.as_object()) {
        fields.extend(more.clone());
    }
    serde_json::to_vec(&value).unwrap()
}

fn tool(name: &str, command: &str) -> Value {
    json!({
        "turn_id": "01a27f50-2712-7f11-a7a7-5b6d0c7f5a01",
        "tool_name": name,
        "tool_input": {"command": command},
        "tool_use_id": "call1"
    })
}

fn key() -> SessionKey {
    SessionKey::fixture(SESSION)
}

fn cwd() -> PathBuf {
    PathBuf::from("/work/api")
}

fn before(call: ToolCall) -> HostEvent {
    HostEvent::BeforeTool {
        session_key: key(),
        cwd: cwd(),
        call,
        thread: Thread::Main,
        agent: None,
    }
}

fn edit(paths: &[&str]) -> ToolCall {
    ToolCall::Edit {
        paths: paths.iter().map(PathBuf::from).collect(),
    }
}

/// A patch over several files, with both ends of a move, a path with a space, an added line and a
/// line left as it is that each read like a header.
const PATCH: &str = "*** Begin Patch
*** Add File: a b.txt
+*** Delete File: added.txt
   *** Update File: src/x.rs
*** Move to: src/y.rs
@@
 *** Delete File: kept.txt
-old
+new
*** Delete File: z.txt
*** End Patch";

fn events() -> Vec<EventFixture> {
    let pre = |extra: &Value| hook_input("PreToolUse", extra);
    let inside_agent = json!({"agent_id": AGENT, "agent_type": "default"});
    let mut agents_command = tool("Bash", "ls");
    if let (Some(fields), Some(more)) = (agents_command.as_object_mut(), inside_agent.as_object()) {
        fields.extend(more.clone());
    }
    vec![
        EventFixture::parses(
            "session-start",
            &hook_input("SessionStart", &json!({"source": "startup"})),
            HostEvent::SessionStarted {
                session_key: key(),
                cwd: cwd(),
            },
        ),
        EventFixture::parses(
            "pre-tool-use",
            &pre(&tool("apply_patch", PATCH)),
            before(edit(&["a b.txt", "src/x.rs", "src/y.rs", "z.txt"])),
        ),
        EventFixture::parses(
            "pre-tool-use",
            &pre(&tool("Bash", "make release")),
            before(ToolCall::Shell {
                command: "make release".to_owned(),
            }),
        ),
        EventFixture::parses(
            "pre-tool-use",
            &pre(&agents_command),
            HostEvent::BeforeTool {
                session_key: key(),
                cwd: cwd(),
                call: ToolCall::Shell {
                    command: "ls".to_owned(),
                },
                thread: Thread::Subagent,
                agent: AgentKey::parse(AGENT).ok(),
            },
        ),
        EventFixture::parses(
            "pre-tool-use",
            &pre(&json!({"tool_name": "mcp__yw__yw_status", "tool_input": {}})),
            before(ToolCall::Other),
        ),
        EventFixture::refuses(
            "pre-tool-use",
            &pre(&tool("apply_patch", "*** Begin Patch\n*** End Patch")),
        ),
        EventFixture::refuses("pre-tool-use", &pre(&tool("Bash", ""))),
        EventFixture::refuses("pre-tool-use", &pre(&json!({"tool_input": {}}))),
        EventFixture::refuses(
            "pre-tool-use",
            &hook_input("PostToolUse", &tool("Bash", "ls")),
        ),
        EventFixture::parses(
            "post-tool-use",
            &hook_input("PostToolUse", &tool("Bash", "ls")),
            HostEvent::AfterTool {
                session_key: key(),
                cwd: cwd(),
                thread: Thread::Main,
                agent: None,
            },
        ),
        EventFixture::parses(
            "user-prompt-submit",
            &hook_input("UserPromptSubmit", &json!({"prompt": "fix the totals"})),
            HostEvent::PromptSubmitted {
                session_key: key(),
                cwd: cwd(),
                thread: Thread::Main,
            },
        ),
        EventFixture::parses(
            "stop",
            &hook_input("Stop", &json!({"stop_hook_active": false})),
            HostEvent::Stopped {
                session_key: key(),
                cwd: cwd(),
            },
        ),
        EventFixture::parses(
            "subagent-stop",
            &hook_input("SubagentStop", &inside_agent),
            HostEvent::AgentEnded {
                session_key: key(),
                cwd: cwd(),
                agent: AgentKey::parse(AGENT).unwrap(),
            },
        ),
        EventFixture::refuses("subagent-stop", &hook_input("SubagentStop", &json!({}))),
        EventFixture::parses(
            "session-end",
            &hook_input("SessionEnd", &json!({"reason": "other"})),
            HostEvent::SessionEnded {
                session_key: key(),
                cwd: cwd(),
            },
        ),
        EventFixture::refuses("session-start", br#"{"session_id":"","cwd":"/work"}"#),
        EventFixture::refuses("session-start", br#"{"session_id":"s-1","cwd":""}"#),
    ]
}

fn replies() -> Vec<ReplyFixture> {
    let told = || GuardOutcome::NoObjection {
        context: Some(Text::new("a message from alice")),
        notice: Some(Text::new("yw: the server is away.")),
    };
    let mut replies: Vec<ReplyFixture> = EVENTS
        .iter()
        .map(|event| {
            let fixture = ReplyFixture::outcome(told())
                .on(event.argument)
                .allows()
                .carries_notice("yw: the server is away.");
            match event.argument {
                "stop" | "subagent-stop" | "session-end" => fixture,
                _ => fixture.carries_context("a message from alice"),
            }
        })
        .collect();
    replies.push(
        ReplyFixture::outcome(GuardOutcome::silent())
            .on("stop")
            .allows(),
    );
    replies.push(
        ReplyFixture::outcome(GuardOutcome::Deny {
            reason: Text::new("src/billing/a.rs is in the area api:billing, which alice holds."),
        })
        .on("pre-tool-use")
        .denies("src/billing/a.rs is in the area api:billing, which alice holds."),
    );
    replies
}

/// Reads a reply as Codex does: exit `0`, then nothing or exactly one JSON object of fields it
/// knows. A `hookSpecificOutput` names its event, and the only decision it may carry is a refusal.
struct CodexReader;

impl ReplyReader for CodexReader {
    fn read(&self, reply: &HostReply) -> Option<ReadReply> {
        if reply.exit != 0 {
            return None;
        }
        let value: Value = if reply.stdout.is_empty() {
            json!({})
        } else {
            serde_json::from_slice(&reply.stdout).ok()?
        };
        let known = ["hookSpecificOutput", "systemMessage"];
        if !value.as_object()?.keys().all(|k| known.contains(&&**k)) {
            return None;
        }
        let specific = &value["hookSpecificOutput"];
        if !specific.is_null() {
            let name = specific["hookEventName"].as_str()?;
            EVENTS.iter().find(|event| event.name == name)?;
        }
        let text = |value: &Value| value.as_str().map(str::to_owned);
        Some(ReadReply {
            denies: match specific["permissionDecision"].as_str() {
                None => false,
                Some("deny") => true,
                Some(_) => return None,
            },
            reason: text(&specific["permissionDecisionReason"]),
            context: text(&specific["additionalContext"]),
            notice: text(&value["systemMessage"]),
        })
    }
}

#[test]
fn codex_passes_the_conformance_kit() {
    let fixtures = Fixtures {
        events: events(),
        replies: replies(),
    };
    assert_eq!(conformance::check(&Codex, &fixtures, &CodexReader), Ok(()));
}

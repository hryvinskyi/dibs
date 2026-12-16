//! Codex's hook input, read as a neutral event.

use std::path::PathBuf;

use serde::Deserialize;

use yw_agent_host::adapter::ParseError;
use yw_agent_host::event::{AgentKey, HostEvent, SessionKey, Thread, ToolCall};

use crate::event::{HookEvent, Moment};
use crate::patch;

/// The fields of the input the guard reads; every other field is ignored.
#[derive(Deserialize)]
struct Input {
    session_id: String,
    cwd: String,
    #[serde(default)]
    hook_event_name: Option<String>,
    #[serde(default)]
    agent_id: Option<String>,
    #[serde(default)]
    tool_name: Option<String>,
    #[serde(default)]
    tool_input: Option<serde_json::Value>,
}

fn malformed(reason: impl Into<String>) -> ParseError {
    ParseError::Malformed(reason.into())
}

/// The neutral event the input of `hook` is.
///
/// # Errors
/// [`ParseError::Malformed`] when the input is not a hook input of Codex, names another event, or
/// lacks what the event needs.
pub fn parse(hook: HookEvent, input: &[u8]) -> Result<HostEvent, ParseError> {
    let input: Input = serde_json::from_slice(input)
        .map_err(|error| malformed(format!("not a Codex hook input ({error})")))?;
    if let Some(name) = input.hook_event_name.as_deref()
        && name != hook.name
    {
        return Err(malformed(format!(
            "the input is for the event {name}, but the hook was run as {}",
            hook.argument
        )));
    }
    let session_key = SessionKey::parse(&input.session_id)
        .ok_or_else(|| malformed("session_id is 1 to 256 characters with no control characters"))?;
    if input.cwd.is_empty() {
        return Err(malformed("cwd is empty"));
    }
    let cwd = PathBuf::from(&input.cwd);
    let agent_id = input.agent_id.as_deref().filter(|id| !id.is_empty());
    let thread = if agent_id.is_some() {
        Thread::Subagent
    } else {
        Thread::Main
    };
    let agent = agent_id.and_then(|id| AgentKey::parse(id).ok());
    Ok(match hook.moment {
        Moment::SessionStarted => HostEvent::SessionStarted { session_key, cwd },
        Moment::BeforeTool => HostEvent::BeforeTool {
            session_key,
            cwd,
            call: tool_call(input.tool_name.as_deref(), input.tool_input.as_ref())?,
            thread,
            agent,
        },
        Moment::AfterTool => HostEvent::AfterTool {
            session_key,
            cwd,
            thread,
            agent,
        },
        Moment::PromptSubmitted => HostEvent::PromptSubmitted {
            session_key,
            cwd,
            thread,
        },
        Moment::Stopped => HostEvent::Stopped { session_key, cwd },
        Moment::AgentEnded => HostEvent::AgentEnded {
            session_key,
            cwd,
            agent: agent.ok_or_else(|| {
                malformed("agent_id is 1 to 64 printable characters with no whitespace")
            })?,
        },
        Moment::SessionEnded => HostEvent::SessionEnded { session_key, cwd },
    })
}

/// The tool about to run.
fn tool_call(
    name: Option<&str>,
    tool_input: Option<&serde_json::Value>,
) -> Result<ToolCall, ParseError> {
    let name = name.ok_or_else(|| malformed("tool_name is missing"))?;
    let command = || {
        tool_input
            .and_then(|fields| fields.get("command"))
            .and_then(serde_json::Value::as_str)
            .filter(|command| !command.is_empty())
            .ok_or_else(|| malformed(format!("the {name} tool's input has no command")))
    };
    match name {
        "Bash" => Ok(ToolCall::Shell {
            command: command()?.to_owned(),
        }),
        "apply_patch" => {
            let paths = patch::files(command()?);
            if paths.is_empty() {
                return Err(malformed("the patch names no file"));
            }
            Ok(ToolCall::Edit { paths })
        }
        _ => Ok(ToolCall::Other),
    }
}

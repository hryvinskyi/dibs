//! The guard's outcome, written as the JSON object Codex reads from a command hook.

use serde::Serialize;

use yw_agent_host::adapter::HostReply;
use yw_agent_host::outcome::GuardOutcome;
use yw_agent_host::text::Text;

use crate::event::HookEvent;

/// The only permission decision this adapter writes. Codex fails a hook that asks the person, and
/// an approval would skip the prompt the person's own settings ask for.
const DENY: &str = "deny";

/// A hook's output: the event's own fields and the line for the person.
#[derive(Default, Serialize)]
struct Output<'a> {
    #[serde(rename = "hookSpecificOutput", skip_serializing_if = "Option::is_none")]
    specific: Option<Specific<'a>>,
    #[serde(rename = "systemMessage", skip_serializing_if = "Option::is_none")]
    system_message: Option<String>,
}

/// `hookSpecificOutput`.
#[derive(Serialize)]
#[serde(untagged)]
enum Specific<'a> {
    /// The tool is not run.
    Denied {
        #[serde(rename = "hookEventName")]
        event: &'static str,
        #[serde(rename = "permissionDecision")]
        decision: &'static str,
        #[serde(rename = "permissionDecisionReason")]
        reason: &'a str,
    },
    /// Text for the agent.
    Told {
        #[serde(rename = "hookEventName")]
        event: &'static str,
        #[serde(rename = "additionalContext")]
        context: &'a str,
    },
}

/// The reply carrying `outcome` for `event`; `None` when the event is not one Codex sends to yw,
/// which gets only what every event accepts: the line for the person. Nothing to say is no output.
pub fn render(event: Option<HookEvent>, outcome: &GuardOutcome) -> HostReply {
    let line = |text: &Text| Output {
        system_message: Some(text.one_line()),
        ..Output::default()
    };
    let output = match outcome {
        GuardOutcome::Deny { reason } => match event.filter(|event| event.can_deny()) {
            Some(event) => Output {
                specific: Some(Specific::Denied {
                    event: event.name,
                    decision: DENY,
                    reason: reason.as_str(),
                }),
                ..Output::default()
            },
            None => line(reason),
        },
        GuardOutcome::NoObjection { context, notice } => Output {
            specific: event
                .filter(|event| event.carries_context)
                .zip(context.as_ref())
                .map(|(event, context)| Specific::Told {
                    event: event.name,
                    context: context.as_str(),
                }),
            system_message: notice.as_ref().map(Text::one_line),
        },
        GuardOutcome::Worktree { notice, .. } => notice.as_ref().map(line).unwrap_or_default(),
        GuardOutcome::NoWorktree { reason } => line(reason),
    };
    if output.specific.is_none() && output.system_message.is_none() {
        return HostReply::empty();
    }
    let mut stdout = serde_json::to_vec(&output).unwrap_or_default();
    stdout.push(b'\n');
    HostReply::stdout(stdout)
}

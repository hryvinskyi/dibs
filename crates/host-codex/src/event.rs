//! The Codex hook events the guard listens to, by the argument the hook configuration passes and by
//! the name Codex gives them.

/// What an event is to the guard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moment {
    /// The session started.
    SessionStarted,
    /// A tool is about to run.
    BeforeTool,
    /// A tool ran.
    AfterTool,
    /// The person, or the agent that started a subagent, gave a prompt.
    PromptSubmitted,
    /// The main agent finished its turn.
    Stopped,
    /// A subagent finished.
    AgentEnded,
    /// The session ended.
    SessionEnded,
}

/// One hook event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HookEvent {
    /// The argument of `yw hook codex <event>`.
    pub argument: &'static str,
    /// Codex's name of the event: `hook_event_name` in its input, `hookEventName` in a hook's
    /// output.
    pub name: &'static str,
    /// What it is to the guard.
    pub moment: Moment,
    /// Whether text for the agent may go in its reply.
    pub carries_context: bool,
}

/// Every event the guard listens to.
pub const EVENTS: [HookEvent; 7] = [
    HookEvent {
        argument: "session-start",
        name: "SessionStart",
        moment: Moment::SessionStarted,
        carries_context: true,
    },
    HookEvent {
        argument: "pre-tool-use",
        name: "PreToolUse",
        moment: Moment::BeforeTool,
        carries_context: true,
    },
    HookEvent {
        argument: "post-tool-use",
        name: "PostToolUse",
        moment: Moment::AfterTool,
        carries_context: true,
    },
    HookEvent {
        argument: "user-prompt-submit",
        name: "UserPromptSubmit",
        moment: Moment::PromptSubmitted,
        carries_context: true,
    },
    HookEvent {
        argument: "stop",
        name: "Stop",
        moment: Moment::Stopped,
        carries_context: false,
    },
    HookEvent {
        argument: "subagent-stop",
        name: "SubagentStop",
        moment: Moment::AgentEnded,
        carries_context: false,
    },
    HookEvent {
        argument: "session-end",
        name: "SessionEnd",
        moment: Moment::SessionEnded,
        carries_context: false,
    },
];

impl HookEvent {
    /// The event this argument names.
    pub fn from_argument(argument: &str) -> Option<Self> {
        EVENTS
            .iter()
            .copied()
            .find(|event| event.argument == argument)
    }

    /// Whether a refusal on this event stops what it announces: only a tool that has not run yet
    /// can be stopped.
    pub fn can_deny(self) -> bool {
        self.moment == Moment::BeforeTool
    }
}

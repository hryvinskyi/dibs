//! Codex passes its session id to child processes. Its command hook translates
//! lifecycle events and replies at the boundary, using the neutral wire format.

use dibs_agent_host::neutral::Neutral;
use dibs_agent_host::{
    Capabilities, GuardOutcome, HostAdapter, HostEvent, HostId, HostReply, ParseError,
};

/// Codex CLI and its stdio tool server.
#[derive(Debug, Clone, Copy, Default)]
pub struct Codex;

impl HostAdapter for Codex {
    fn id(&self) -> HostId {
        HostId::new("codex")
    }

    fn session_var(&self) -> Option<&'static str> {
        Some("CODEX_SESSION_ID")
    }

    fn capabilities(&self) -> Capabilities {
        Neutral.capabilities()
    }

    fn parse(&self, event: &str, input: &[u8]) -> Result<HostEvent, ParseError> {
        Neutral.parse(event, input)
    }

    fn render(&self, event: &str, outcome: &GuardOutcome) -> HostReply {
        Neutral.render(event, outcome)
    }
}

#[cfg(test)]
mod tests {
    use dibs_agent_host::conformance;
    use dibs_agent_host::neutral::{self, NeutralReader};

    use super::*;

    #[test]
    fn hook_protocol_conforms() {
        assert_eq!(
            conformance::check(&Codex, &neutral::fixtures(), &NeutralReader),
            Ok(())
        );
    }
}

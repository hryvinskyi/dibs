//! The outside tracker yw writes its items to: the issues it opens, the board rows it keeps, the
//! comments and closes it posts, the rules that order those writes, and the rule that decides
//! when an item gets an issue.

mod action;
mod allowance;
mod board;
mod kinds;
mod pacing;
mod passes;
mod projection;
mod publish;
mod values;

pub use action::{
    Action, ActionKind, ActionPayload, ActionState, ActionTransitionError, Close, Comment,
    CreateIssue, MEMBER_REMOVED, NewAction,
};
pub use allowance::TokenAllowance;
pub use board::{
    BoardMismatch, OfferedField, OptionMatch, STATUS_FIELD, board_mismatch, match_field,
    match_option,
};
pub use kinds::{
    Arrival, CloseRules, CommentRules, CreateIssueRules, KindRules, Needs, SetFieldsRules, blockers,
};
pub use pacing::{
    LOWEST_GRAPH_POINTS, MOST_ACTIONS_A_PASS, MOST_ATTEMPTS, MOST_WRITES_AN_HOUR, PASS_HOLD,
    WRITE_SPACING, Waiting, pause_wait, retry_wait, take_turns,
};
pub use passes::TrackerPass;
pub use projection::{Effect, RowProjection, WrittenRow, effects};
pub use publish::{Publication, PublishCase, PublishDecision, decide_publish};
pub(crate) use values::is_github_account;
pub use values::{
    BoardFieldName, CloseReason, ColumnName, CommentBody, CommentMarker, IssueBody, IssueNumber,
    TrackerRepo, TrackerValueError, issue_marker, issue_number,
};

#[cfg(test)]
mod action_tests;
#[cfg(test)]
mod allowance_tests;
#[cfg(test)]
mod board_tests;
#[cfg(test)]
mod kinds_tests;
#[cfg(test)]
mod pacing_tests;
#[cfg(test)]
mod projection_tests;
#[cfg(test)]
mod publish_tests;
#[cfg(test)]
mod values_tests;

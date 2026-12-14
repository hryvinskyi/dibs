//! A tracker action's states: the names they are stored by, which of them are finished, and the
//! moves each state allows.

use crate::ids::{ActionId, ItemId};
use crate::testing::{ALICE, at};
use crate::tracker::{Action, ActionPayload, ActionState, ActionTransitionError, MEMBER_REMOVED};

fn action(state: ActionState) -> Action {
    Action {
        id: ActionId(1),
        item: ItemId(7),
        author: Some(ALICE),
        payload: ActionPayload::SetFields,
        login: None,
        state,
        attempts: 2,
        not_before: None,
        last_error: None,
        result: None,
        version: 3,
        created_at: at(0),
        updated_at: at(0),
    }
}

#[test]
fn every_state_is_stored_by_one_name_and_read_back_from_it() {
    let names = [
        (ActionState::Queued, "queued"),
        (ActionState::Held, "held"),
        (ActionState::Running, "running"),
        (ActionState::Done, "done"),
        (ActionState::Failed, "failed"),
        (ActionState::Blocked, "blocked"),
        (ActionState::Cancelled, "cancelled"),
        (ActionState::WaitingForToken, "waiting_for_token"),
        (ActionState::Unknown, "unknown"),
    ];
    assert_eq!(names.len(), ActionState::ALL.len());
    for (state, name) in names {
        assert_eq!(state.key(), name);
        assert_eq!(ActionState::parse(name), Some(state));
    }
    assert_eq!(ActionState::parse("skipped"), None);
}

#[test]
fn done_failed_blocked_and_cancelled_are_finished_and_the_rest_are_not() {
    let rows = [
        (ActionState::Queued, false),
        (ActionState::Held, false),
        (ActionState::Running, false),
        (ActionState::Done, true),
        (ActionState::Failed, true),
        (ActionState::Blocked, true),
        (ActionState::Cancelled, true),
        (ActionState::WaitingForToken, false),
        (ActionState::Unknown, false),
    ];
    for (state, finished) in rows {
        assert_eq!(state.is_finished(), finished, "{state:?}");
    }
}

#[test]
fn every_unfinished_action_can_be_blocked_and_no_finished_one() {
    for state in ActionState::ALL {
        let mut blocked = action(state);
        let outcome = blocked.block(at(5), MEMBER_REMOVED);
        if state.is_finished() {
            assert_eq!(
                outcome,
                Err(ActionTransitionError {
                    from: state,
                    to: ActionState::Blocked
                }),
                "{state:?}"
            );
            assert_eq!(blocked, action(state), "{state:?} is left as it was");
        } else {
            assert_eq!(outcome, Ok(()), "{state:?}");
            assert_eq!(blocked.state, ActionState::Blocked);
            assert_eq!(blocked.last_error.as_deref(), Some("member_removed"));
            assert_eq!(blocked.attempts, 2, "blocking spends no attempt");
            assert_eq!(blocked.version, 4);
            assert_eq!(blocked.updated_at, at(5));
        }
    }
}

#[test]
fn a_held_intent_ends_done_with_its_result_or_unknown_when_nobody_saw_its_outcome() {
    let mut done = action(ActionState::Held);
    done.succeed(at(1), "gh:acme/widgets#42").unwrap();
    assert_eq!(done.state, ActionState::Done);
    assert_eq!(done.result.as_deref(), Some("gh:acme/widgets#42"));
    assert_eq!(done.version, 4);

    let mut lost = action(ActionState::Held);
    lost.lose(at(1)).unwrap();
    assert_eq!(lost.state, ActionState::Unknown);

    for (mut queued, to) in [
        (action(ActionState::Queued), ActionState::Done),
        (action(ActionState::Queued), ActionState::Unknown),
    ] {
        let outcome = if to == ActionState::Done {
            queued.succeed(at(1), "x")
        } else {
            queued.lose(at(1))
        };
        assert_eq!(
            outcome,
            Err(ActionTransitionError {
                from: ActionState::Queued,
                to
            })
        );
    }
}

#[test]
fn only_an_action_waiting_for_its_token_goes_back_in_the_queue() {
    let mut waiting = action(ActionState::WaitingForToken);
    waiting.requeue(at(2)).unwrap();
    assert_eq!(waiting.state, ActionState::Queued);
    assert_eq!(waiting.attempts, 2);
    assert_eq!(
        action(ActionState::Blocked).requeue(at(2)),
        Err(ActionTransitionError {
            from: ActionState::Blocked,
            to: ActionState::Queued
        })
    );
}

#[test]
fn an_action_that_has_not_started_can_be_cancelled_and_a_running_one_cannot() {
    for state in [ActionState::Queued, ActionState::WaitingForToken] {
        let mut cancelled = action(state);
        cancelled.cancel(at(3), "superseded").unwrap();
        assert_eq!(cancelled.state, ActionState::Cancelled, "{state:?}");
        assert_eq!(cancelled.result.as_deref(), Some("superseded"));
    }
    assert_eq!(
        action(ActionState::Running).cancel(at(3), "superseded"),
        Err(ActionTransitionError {
            from: ActionState::Running,
            to: ActionState::Cancelled
        })
    );
}

#[test]
fn a_write_whose_token_the_tracker_refused_waits_for_its_authors_token_spending_no_attempt() {
    for state in [ActionState::Held, ActionState::Running] {
        let mut waiting = action(state);
        waiting.wait_for_token(at(4)).unwrap();
        assert_eq!(waiting.state, ActionState::WaitingForToken, "{state:?}");
        assert_eq!(waiting.attempts, 2, "{state:?}");
        assert_eq!(waiting.version, 4);
    }
    assert_eq!(
        action(ActionState::Queued).wait_for_token(at(4)),
        Err(ActionTransitionError {
            from: ActionState::Queued,
            to: ActionState::WaitingForToken
        })
    );
}

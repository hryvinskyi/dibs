//! What each commit does with the change of a project served here, and of one that moved to
//! another server.

use yw_domain::event::Pruned;
use yw_domain::retention::PruneCounts;

use super::*;
use crate::use_cases::testing::Env;

/// A change of the project, recorded as one event in a transaction still open.
async fn changed(env: &Env) -> Work {
    let mut work = Work::begin_unattended(&*env.deps.store, env.project)
        .await
        .unwrap();
    let change = EventKind::Pruned(Pruned {
        counts: PruneCounts::default(),
    });
    work.record(env.now(), change).await.unwrap();
    work
}

/// How many events the project's log holds, and how many times its followers were woken.
async fn kept(env: &Env) -> (usize, usize) {
    (env.events().await.len(), env.fakes.notifier.calls().len())
}

#[tokio::test]
async fn a_change_of_a_moved_project_is_refused_with_where_it_moved_and_nothing_is_stored() {
    let sentences = [
        (
            Some("https://yw.example.com"),
            "this project moved to https://yw.example.com; here it can only be read, so work on it there",
        ),
        (
            None,
            "this project moved to another server; here it can only be read, so ask its admin for the new address",
        ),
    ];
    for (to, sentence) in sentences {
        let env = Env::new().await;
        env.move_away(to).await;
        let before = kept(&env).await;
        let refusals = [
            changed(&env).await.commit(&*env.deps.notifier).await,
            changed(&env).await.commit_quietly().await,
        ];
        for refused in refusals {
            let refused = refused.unwrap_err();
            assert_eq!(refused.code(), "project_moved");
            assert_eq!(refused.to_string(), sentence);
        }
        assert_eq!(kept(&env).await, before, "{to:?}");
    }
}

#[tokio::test]
async fn what_a_read_found_changed_is_stored_unless_the_project_moved_and_is_answered_either_way() {
    for (moved, stored) in [(false, 1), (true, 0)] {
        let env = Env::new().await;
        if moved {
            env.move_away(None).await;
        }
        let (events, woken) = kept(&env).await;
        let work = changed(&env).await;
        work.commit_reading(&*env.deps.notifier).await.unwrap();
        assert_eq!(
            kept(&env).await,
            (events + stored, woken + stored),
            "moved: {moved}"
        );
        let work = changed(&env).await;
        work.commit_reading_quietly().await.unwrap();
        assert_eq!(
            kept(&env).await,
            (events + 2 * stored, woken + stored),
            "moved: {moved}"
        );
    }
}

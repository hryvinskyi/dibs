//! A reading pass whose project moves to another server while it runs.

use tracing::Level;

use super::*;
use crate::use_cases::testing::credentials::MadeUpTokens;
use crate::use_cases::testing::log::Log;
use crate::use_cases::testing::{Env, TRACKED, document, move_away};

/// A pass of one step, during which the project moves before the step stores what it found.
struct MovesMidStep(Arc<dyn Store>);

impl ReadingPass for MovesMidStep {
    fn pass(&self) -> TrackerPass {
        TrackerPass::Ingest
    }

    fn steps(&self, _: &TrackerSettings) -> Vec<Box<dyn PassStep + '_>> {
        vec![Box::new(MovingStep(&*self.0))]
    }
}

struct MovingStep<'a>(&'a dyn Store);

#[async_trait]
impl PassStep for MovingStep<'_> {
    fn name(&self) -> String {
        "issues acme/widgets".to_owned()
    }

    async fn run(&self, run: &mut PassRun<'_>) -> StepResult {
        move_away(self.0, run.project, None).await;
        let work = Work::begin_unattended(self.0, run.project).await?;
        work.commit_quietly().await?;
        Ok(())
    }
}

#[tokio::test]
async fn a_pass_whose_project_moves_under_it_ends_without_a_failure_or_a_word_above_debug() {
    let env = Env::new().await;
    let mut tx = env.deps.store.begin().await.unwrap();
    tx.put_settings(env.project, &document(TRACKED))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let passes = ReaderPasses::new(&env.deps, Arc::new(MadeUpTokens(|| Ok(Some(1)))));
    let log = Log::default();
    let _listening = log.capture();

    let report = passes
        .run_all(&MovesMidStep(env.deps.store.clone()))
        .await
        .unwrap();

    assert!(report.failed.is_empty(), "{:?}", report.failed);
    let loud: Vec<_> = log
        .events()
        .into_iter()
        .filter(|event| event.level < Level::DEBUG)
        .collect();
    assert!(loud.is_empty(), "{loud:?}");
    let mut tx = env.deps.store.read().await.unwrap();
    let project = tx.project(env.project).await.unwrap().unwrap();
    assert!(project.moved.is_some(), "the step ran");
    assert!(
        tx.tracker_pass(env.project, TrackerPass::Ingest)
            .await
            .unwrap()
            .is_none_or(|record| record.last_ended_at.is_none()),
        "the end of the pass is not stored"
    );
}

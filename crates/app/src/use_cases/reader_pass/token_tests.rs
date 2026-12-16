//! A reading pass whose reader deletes or replaces their token while it runs.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use super::*;
use crate::ports::{CredentialsError, RefusedReason, StoreError};
use crate::use_cases::testing::credentials::{MadeUpTokens, made_up_token};
use crate::use_cases::testing::{Env, TRACKED, document};

/// What happens during the first step of a pass that began under token 1.
#[derive(Debug, Clone, Copy)]
enum Meanwhile {
    Deleted,
    Replaced,
    ReplacedAndTheOldOneRefused,
}

/// A pass of two steps: that happens during the first, and the second keeps the token it reads
/// under.
struct TwoSteps {
    meanwhile: Meanwhile,
    stored: Arc<Mutex<Option<u8>>>,
    second_read_under: Mutex<Option<String>>,
}

impl ReadingPass for TwoSteps {
    fn pass(&self) -> TrackerPass {
        TrackerPass::Ingest
    }

    fn steps(&self, _: &TrackerSettings) -> Vec<Box<dyn PassStep + '_>> {
        vec![Box::new(First(self)), Box::new(Second(self))]
    }
}

struct First<'a>(&'a TwoSteps);

#[async_trait]
impl PassStep for First<'_> {
    fn name(&self) -> String {
        "first".to_owned()
    }

    async fn run(&self, _: &mut PassRun<'_>) -> StepResult {
        let (stored, answer) = match self.0.meanwhile {
            Meanwhile::Deleted => (None, Ok(())),
            Meanwhile::Replaced => (Some(2), Ok(())),
            Meanwhile::ReplacedAndTheOldOneRefused => {
                let refused = TrackerError::TokenRefused(RefusedReason::Refused);
                (Some(2), Err(refused.into()))
            }
        };
        *self.0.stored.lock().unwrap() = stored;
        answer
    }
}

struct Second<'a>(&'a TwoSteps);

#[async_trait]
impl PassStep for Second<'_> {
    fn name(&self) -> String {
        "second".to_owned()
    }

    async fn run(&self, run: &mut PassRun<'_>) -> StepResult {
        let token = run.token.expose().to_owned();
        *self.0.second_read_under.lock().unwrap() = Some(token);
        Ok(())
    }
}

/// A project whose tracker alice reads.
async fn tracked() -> Env {
    let env = Env::new().await;
    let mut tx = env.deps.store.begin().await.unwrap();
    tx.put_settings(env.project, &document(TRACKED))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    env
}

#[tokio::test]
async fn a_step_reads_under_the_token_its_reader_stores_then_and_only_one_gone_stops_the_pass() {
    for (meanwhile, second_read_under, stopped) in [
        (Meanwhile::Deleted, None, Some(StopReason::NoReaderToken)),
        (Meanwhile::Replaced, Some(made_up_token(2)), None),
        (
            Meanwhile::ReplacedAndTheOldOneRefused,
            Some(made_up_token(2)),
            None,
        ),
    ] {
        let env = tracked().await;
        let stored = Arc::new(Mutex::new(Some(1)));
        let now = stored.clone();
        let tokens = MadeUpTokens(move || Ok(*now.lock().unwrap()));
        let passes = ReaderPasses::new(&env.deps, Arc::new(tokens));
        let job = TwoSteps {
            meanwhile,
            stored,
            second_read_under: Mutex::new(None),
        };

        let end = passes.run(&job, env.project).await.unwrap();

        let read_under = job.second_read_under.lock().unwrap().clone();
        assert_eq!(read_under, second_read_under, "{meanwhile:?}");
        let stop = match end {
            PassEnd::Stopped(stop) => Some(stop.reason),
            PassEnd::Ran | PassEnd::Skipped => None,
        };
        assert_eq!(stop, stopped, "{meanwhile:?}");
    }
}

/// A pass of one step whose read the tracker refuses, the stored tokens failing to be read from
/// then on.
struct RefusedAsTheStoreFails(Arc<AtomicBool>);

impl ReadingPass for RefusedAsTheStoreFails {
    fn pass(&self) -> TrackerPass {
        TrackerPass::Ingest
    }

    fn steps(&self, _: &TrackerSettings) -> Vec<Box<dyn PassStep + '_>> {
        vec![Box::new(RefusedStep(&self.0))]
    }
}

struct RefusedStep<'a>(&'a AtomicBool);

#[async_trait]
impl PassStep for RefusedStep<'_> {
    fn name(&self) -> String {
        "refused".to_owned()
    }

    async fn run(&self, _: &mut PassRun<'_>) -> StepResult {
        self.0.store(true, Ordering::SeqCst);
        Err(TrackerError::TokenRefused(RefusedReason::Refused).into())
    }
}

#[tokio::test]
async fn a_pass_whose_refused_token_cannot_be_looked_up_lets_the_project_go() {
    let env = tracked().await;
    let store_fails = Arc::new(AtomicBool::new(false));
    let fails = store_fails.clone();
    let tokens = MadeUpTokens(move || {
        if fails.load(Ordering::SeqCst) {
            return Err(CredentialsError::Store(StoreError::Corrupt {
                what: "a made-up fault".to_owned(),
            }));
        }
        Ok(Some(1))
    });
    let passes = ReaderPasses::new(&env.deps, Arc::new(tokens));
    let job = RefusedAsTheStoreFails(store_fails.clone());

    let failed = passes.run(&job, env.project).await;

    assert!(matches!(failed, Err(AppError::Store(_))), "{failed:?}");
    store_fails.store(false, Ordering::SeqCst);
    let next = passes.run(&job, env.project).await;
    assert!(!matches!(next, Ok(PassEnd::Skipped)), "the hold was kept");
}

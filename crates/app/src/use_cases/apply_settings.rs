//! Replacing a project's settings.

use std::sync::Arc;

use yw_domain::event::{EventKind, SettingsChanged};
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::MemberId;
use yw_domain::item::Stage;
use yw_domain::ref_scheme::RefSchemeRegistry;
use yw_domain::settings::{ProjectSettings, SettingsDocument, TrackerSettings};
use yw_domain::slot::decide_slots_removed;
use yw_domain::tracker::{
    OfferedField, Publication, PublishCase, PublishDecision, board_mismatch, decide_publish,
};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, TrackerRefused};
use crate::outbox;
use crate::ports::{
    BoardCatalog, Clock, EventNotifier, IdGen, Store, StoreError, TrackerCredentials, TrackerError,
};
use crate::publishing::from_credentials;
use crate::records::{PublishedFilter, QueueFilter, QueuePosition};
use crate::tracker_token::TrackerToken;
use crate::use_cases::radar::Radar;
use crate::work::Work;

/// How many items one read of the queue takes while the items to publish are filed.
const PAGE: usize = 200;

/// The settings now in force.
#[derive(Debug, Clone)]
pub struct AppliedSettings {
    /// The settings.
    pub settings: ProjectSettings,
    /// Whether they differ from the ones before.
    pub changed: bool,
}

/// Validates a settings document — one repository's areas and rules at the top level, or several
/// repositories under `repos` — and makes it the project's settings. The document is stored in its
/// normal form, so applying the same settings again changes nothing and appends no event. A slot
/// the new settings no longer declare loses its hold, its queue and its offer in the same
/// transaction, each recorded as ended by the admin. The contract and same-file overlaps are
/// derived again under the new areas, contracts, area dependencies and hot-file rules: those no
/// longer found end, and those that are new are announced.
///
/// A tracker table that is new or changed is checked against the tracker before anything is
/// saved, with the applying admin's own token: the reader it names must be a member with a usable
/// token, and the board must offer every column it names, every field it maps, and every value
/// each mapped field may carry, matched as the tracker's writes match them. A server with no
/// connection to the tracker refuses a tracker table at all. When the tracker is turned on, or
/// its rule for publishing changes, the opening of every open, unpublished item the new rule
/// publishes is filed for the worker in the same transaction; switching the rule back opens and
/// closes nothing.
pub struct ApplySettings {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    notifier: Arc<dyn EventNotifier>,
    hot_rules: Arc<HotRuleRegistry>,
    ref_schemes: Arc<RefSchemeRegistry>,
    credentials: Arc<dyn TrackerCredentials>,
    boards: Option<Arc<dyn BoardCatalog>>,
    connected: bool,
}

impl ApplySettings {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ids: deps.ids.clone(),
            notifier: deps.notifier.clone(),
            hot_rules: deps.hot_rules.clone(),
            ref_schemes: deps.ref_schemes.clone(),
            credentials: deps.credentials(),
            boards: deps.board_catalog.clone(),
            connected: deps.tracker.is_some(),
        }
    }

    /// Applies the document.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] unless the caller is an admin; [`AppError::Settings`] naming the
    /// first setting at fault; [`TrackerRefused`] when a new or changed tracker table does not
    /// hold against the tracker, or cannot be checked; [`AppError::Store`] when the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        document: SettingsDocument,
    ) -> Result<AppliedSettings, AppError> {
        actor.require_admin()?;
        let settings = ProjectSettings::parse(&document, &self.hot_rules)?;
        let normal = settings.to_document();
        if let Some(tracker) = settings.tracker() {
            let mut read = Work::begin_reading_for(&*self.store, actor).await?;
            let stored = self.stored_tracker(&mut read).await?;
            drop(read);
            if stored.as_ref() != Some(tracker) {
                self.check_board(actor, &settings, tracker).await?;
            }
        }
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let before = work.settings(actor.project).await?;
        let changed = before.as_ref() != Some(&normal);
        if changed {
            let now = self.clock.now();
            let stored = self.stored_tracker(&mut work).await?;
            if let Some(tracker) = settings.tracker() {
                let rule_changed = stored
                    .as_ref()
                    .is_none_or(|stored| stored.publish() != tracker.publish());
                if rule_changed {
                    publish_waiting(&mut work, actor, tracker, now).await?;
                }
            }
            work.put_settings(actor.project, &normal).await?;
            work.record(
                now,
                EventKind::SettingsChanged(SettingsChanged { by: actor.member }),
            )
            .await?;
            let board = work.slot_board(actor.project).await?;
            let removed = decide_slots_removed(&board, settings.slots(), actor.member, now);
            if removed.board != board {
                work.put_slot_board(actor.project, &removed.board).await?;
            }
            for event in removed.events {
                work.record(now, event).await?;
            }
            Radar {
                ids: &*self.ids,
                schemes: &self.ref_schemes,
                settings: &settings,
                now,
            }
            .adopt_settings(&mut work)
            .await?;
        }
        work.commit(&*self.notifier).await?;
        Ok(AppliedSettings { settings, changed })
    }

    /// The tracker table of the settings stored in `work`; `None` when there is none, or the
    /// stored settings no longer parse.
    async fn stored_tracker(&self, work: &mut Work) -> Result<Option<TrackerSettings>, AppError> {
        let project = work.project_id();
        Ok(work
            .settings(project)
            .await?
            .and_then(|document| ProjectSettings::parse(&document, &self.hot_rules).ok())
            .and_then(|stored| stored.tracker().cloned()))
    }

    /// Checks `tracker` against the tracker with the admin's token, outside any transaction.
    ///
    /// # Errors
    /// [`TrackerRefused`] for the first thing that does not hold; [`AppError::Store`] when the
    /// store fails.
    async fn check_board(
        &self,
        actor: &Actor,
        settings: &ProjectSettings,
        tracker: &TrackerSettings,
    ) -> Result<(), AppError> {
        let Some(boards) = self.boards.as_ref().filter(|_| self.connected) else {
            return Err(TrackerRefused::NoConnection.into());
        };
        let project = actor.project;
        let mut read = Work::begin_reading_for(&*self.store, actor).await?;
        let admin = read
            .member(project, actor.member)
            .await?
            .ok_or_else(|| {
                AppError::Store(StoreError::Corrupt {
                    what: format!("member {} of a live session is gone", actor.member),
                })
            })?
            .handle;
        let reader = read.member_by_handle(project, tracker.reader()).await?;
        drop(read);
        let token =
            self.usable_token(actor, actor.member)
                .await?
                .ok_or(TrackerRefused::NoToken {
                    member: admin.clone(),
                })?;
        let reader = reader.ok_or_else(|| TrackerRefused::ReaderUnknown {
            member: tracker.reader().clone(),
        })?;
        if self.usable_token(actor, reader.id).await?.is_none() {
            return Err(TrackerRefused::ReaderWithoutToken {
                member: tracker.reader().clone(),
            }
            .into());
        }
        let shape = match boards.board(&token, tracker.board()).await {
            Ok(shape) => shape,
            Err(TrackerError::TokenRefused(reason)) => {
                self.credentials
                    .mark_refused(project, actor.member, self.clock.now(), reason)
                    .await
                    .map_err(from_credentials)?;
                return Err(TrackerRefused::TokenRefusedNow { member: admin }.into());
            }
            Err(error) => {
                tracing::warn!(error = ?error, "a board could not be read");
                return Err(TrackerRefused::BoardUnreachable.into());
            }
        };
        let fields: Vec<OfferedField<'_>> = shape
            .fields
            .iter()
            .map(|field| OfferedField {
                name: &field.name,
                options: &field.options,
            })
            .collect();
        match board_mismatch(tracker, settings.lists(), &fields) {
            Some(mismatch) => Err(TrackerRefused::UnknownOption(mismatch).into()),
            None => Ok(()),
        }
    }

    /// The member's usable token.
    async fn usable_token(
        &self,
        actor: &Actor,
        member: MemberId,
    ) -> Result<Option<TrackerToken>, AppError> {
        self.credentials
            .token_for(actor.project, member)
            .await
            .map_err(from_credentials)
    }
}

/// Files, in `work`, the opening of every open, unpublished item that `tracker`'s rule publishes,
/// authored by the admin whose settings ask for it; an item whose opening is filed already keeps
/// that one.
///
/// # Errors
/// [`AppError::Store`] when the store fails.
async fn publish_waiting(
    work: &mut Work,
    actor: &Actor,
    tracker: &TrackerSettings,
    now: time::OffsetDateTime,
) -> Result<(), AppError> {
    let project = actor.project;
    let filter = QueueFilter {
        stages: Stage::ALL
            .into_iter()
            .filter(|stage| *stage != Stage::Closed)
            .collect(),
        published: Some(PublishedFilter {
            published: false,
            prefixes: tracker
                .repos()
                .iter()
                .map(|tracked| tracked.repo.reference_prefix())
                .collect(),
        }),
        ..QueueFilter::default()
    };
    let mut after: Option<QueuePosition> = None;
    loop {
        let page = work
            .items_in_queue(project, &filter, after.as_ref(), PAGE)
            .await?;
        let Some(last) = page.last() else {
            break;
        };
        after = Some(QueuePosition {
            rank: last.rank.clone(),
            id: last.id,
        });
        for item in &page {
            let publication = tracker.publication(item.external_ref.as_ref());
            if publication != Publication::Unpublished {
                continue;
            }
            let case = PublishCase {
                publication: &publication,
                stage: item.stage,
                claiming: false,
                severity: item.severity,
                asked: false,
                repository: &item.repository,
            };
            if let PublishDecision::Now(repo) = decide_publish(&case, tracker) {
                outbox::open_later(
                    &mut **work,
                    project,
                    item.id,
                    outbox::opening_of(item, repo),
                    Some(actor.member),
                    now,
                )
                .await?;
            }
        }
        if page.len() < PAGE {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::use_cases::testing::{Env, SETTINGS, document};

    #[tokio::test]
    async fn applying_the_same_settings_twice_changes_them_once() {
        let env = Env::new().await;
        let changes = |kinds: &[EventKind]| {
            kinds
                .iter()
                .filter(|k| matches!(k, EventKind::SettingsChanged(_)))
                .count()
        };
        assert_eq!(changes(&env.kinds_after(0).await), 1);
        let calls = env.fakes.notifier.calls().len();
        let applied = ApplySettings::new(&env.deps)
            .execute(&env.alice.actor, document(SETTINGS))
            .await
            .unwrap();
        assert!(!applied.changed);
        assert_eq!(changes(&env.kinds_after(0).await), 1);
        assert_eq!(env.fakes.notifier.calls().len(), calls);
    }

    #[tokio::test]
    async fn a_change_is_recorded_and_announced() {
        let env = Env::new().await;
        let before = env.events().await.len();
        let applied = ApplySettings::new(&env.deps)
            .execute(
                &env.alice.actor,
                document(r#"{"areas":[{"name":"billing","paths":["billing/**"]}]}"#),
            )
            .await
            .unwrap();
        assert!(applied.changed);
        let kinds = env.kinds_after(before).await;
        assert_eq!(
            kinds,
            [EventKind::SettingsChanged(SettingsChanged {
                by: env.alice.actor.member
            })]
        );
        let last = env.events().await.last().unwrap().id;
        assert_eq!(
            env.fakes.notifier.calls().last(),
            Some(&(env.project, last))
        );
    }

    #[tokio::test]
    async fn invalid_settings_and_non_admins_are_refused() {
        let env = Env::new().await;
        let apply = ApplySettings::new(&env.deps);
        let invalid = apply
            .execute(
                &env.alice.actor,
                document(r#"{"hot":[{"paths":["a/**"],"kind":"owner","area":"nowhere"}]}"#),
            )
            .await
            .unwrap_err();
        assert_eq!(invalid.code(), "invalid_settings");
        let forbidden = apply
            .execute(&env.bob.actor, document(SETTINGS))
            .await
            .unwrap_err();
        assert_eq!(forbidden.code(), "forbidden");
    }

    #[tokio::test]
    async fn settings_with_repositories_are_kept_per_repository() {
        let env = Env::new().await;
        let applied = ApplySettings::new(&env.deps)
            .execute(
                &env.alice.actor,
                document(
                    r#"{"repos":[
                        {"id":"api","remote":"https://example.com/acme/api.git",
                         "areas":[{"name":"billing","paths":["src/billing/**"]}]},
                        {"id":"web","remote":"git@example.com:acme/web.git",
                         "areas":[{"name":"billing","paths":["app/billing/**"]}]}
                    ]}"#,
                ),
            )
            .await
            .unwrap();
        assert!(applied.settings.lists_repositories());
        let remotes: Vec<String> = applied
            .settings
            .repos()
            .iter()
            .map(|r| r.remote.as_ref().unwrap().to_string())
            .collect();
        assert_eq!(remotes, ["example.com/acme/api", "example.com/acme/web"]);
        let me = crate::use_cases::Me::new(&env.deps)
            .execute(&env.bob.actor)
            .await
            .unwrap();
        assert_eq!(me.settings, applied.settings);
    }
}

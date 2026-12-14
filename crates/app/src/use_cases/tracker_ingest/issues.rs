//! The issues of one repository changed since the last pass: each one yw does not know becomes
//! an item, or the issue of the item whose marker it carries; each known one's close or reopen
//! reaches its item.

use async_trait::async_trait;
use time::{Duration, OffsetDateTime};

use yw_domain::event::{CompletedByClose, EventKind, ItemCreated, ItemPublished, ItemUpdated};
use yw_domain::ids::ItemId;
use yw_domain::item::{ItemStatus, SourceId, decide_create_item};
use yw_domain::member::Role;
use yw_domain::tracker::{TrackerRepo, issue_summary, issue_title, marked_item};

use super::Ingest;
use super::cursor::{self, Cursor};
use crate::error::{AppError, Missing};
use crate::ports::{Conditional, IssueListing, IssueState, ListedState, TrackedIssue};
use crate::records::ItemRecord;
use crate::use_cases::claim_ending::{Ending, end_claim, tell_holder};
use crate::use_cases::handover::Handovers;
use crate::use_cases::open_queue::OpenQueue;
use crate::use_cases::reader_pass::{PassRun, PassStep, StepResult};
use crate::work::Work;

/// How far back the first pass reads closed issues.
const CLOSED_WITHIN: Duration = Duration::days(30);

/// The source an item the ingest makes is listed by.
const TRACKER_SOURCE: &str = "tracker";

/// Reads one repository's issues.
pub(super) struct IssuesStep<'a> {
    ingest: &'a Ingest,
    repo: TrackerRepo,
}

impl<'a> IssuesStep<'a> {
    pub(super) const fn new(ingest: &'a Ingest, repo: TrackerRepo) -> Self {
        Self { ingest, repo }
    }

    /// The issues changed since `last`, or, on the first pass, every open issue and those closed
    /// in the last thirty days; `None` when nothing changed.
    async fn listed(
        &self,
        run: &mut PassRun<'_>,
        last: Option<&Cursor>,
    ) -> Result<Option<(Vec<TrackedIssue>, Cursor)>, crate::use_cases::reader_pass::StepFault> {
        let reads = &*self.ingest.reads;
        let Some(last) = last else {
            let open = IssueListing {
                state: ListedState::Open,
                since: None,
            };
            let closed = IssueListing {
                state: ListedState::Closed,
                since: Some(run.started - CLOSED_WITHIN),
            };
            let mut issues = Vec::new();
            for listing in [open, closed] {
                let read = reads.issues(run.token, &self.repo, &listing, None).await?;
                run.spent(read.allowance);
                if let Conditional::Changed { value, .. } = read.value {
                    issues.extend(value);
                }
            }
            let since = cursor::newest(issues.iter().map(|issue| issue.updated_at), run.started);
            return Ok(Some((issues, Cursor { since, etag: None })));
        };
        let listing = IssueListing {
            state: ListedState::All,
            since: Some(last.read_from(cursor::OVERLAP)),
        };
        let read = reads
            .issues(run.token, &self.repo, &listing, last.etag.as_ref())
            .await?;
        run.spent(read.allowance);
        match read.value {
            Conditional::Unchanged => Ok(None),
            Conditional::Changed { value, etag } => {
                let since = cursor::newest(value.iter().map(|issue| issue.updated_at), last.since);
                Ok(Some((value, Cursor { since, etag })))
            }
        }
    }

    /// What `issue` changes in yw, in its own transaction.
    async fn apply(&self, run: &PassRun<'_>, issue: &TrackedIssue) -> Result<(), AppError> {
        let ingest = self.ingest;
        let now = ingest.clock.now();
        let reference = self.repo.issue(issue.number);
        let mut work = Work::begin_unattended(&*ingest.store, run.project).await?;
        let closed = issue.state == IssueState::Closed;
        if let Some(mut record) = work.item_by_ref(run.project, &reference).await? {
            if record.closed != closed {
                self.mark_closed(&mut work, run, &mut record, closed, now)
                    .await?;
            }
        } else if let Some(marked) = marked_item(&issue.body) {
            let found = work.item(run.project, marked).await?;
            if let Some(mut record) = found.filter(|record| record.external_ref.is_none()) {
                work.set_item_ref(run.project, record.id, &reference)
                    .await?;
                work.record(
                    now,
                    EventKind::ItemPublished(ItemPublished {
                        item: record.id,
                        reference: reference.clone(),
                    }),
                )
                .await?;
                record.external_ref = Some(reference);
                if record.closed != closed {
                    self.mark_closed(&mut work, run, &mut record, closed, now)
                        .await?;
                }
            }
        } else if !closed {
            self.create(&mut work, run, issue, now).await?;
        }
        work.commit(&*ingest.notifier).await
    }

    /// Makes an item of `issue`, at its place in the queue.
    async fn create(
        &self,
        work: &mut Work,
        run: &PassRun<'_>,
        issue: &TrackedIssue,
        now: OffsetDateTime,
    ) -> Result<(), AppError> {
        let ingest = self.ingest;
        let reference = self.repo.issue(issue.number);
        let repository = match decide_create_item(
            Some(&reference),
            Role::Importer,
            run.settings,
            &ingest.schemes,
        ) {
            Ok(repository) => repository,
            Err(refused) => {
                tracing::warn!(issue = %reference, refused = %refused, "an issue made no item");
                return Ok(());
            }
        };
        let id = ItemId(ingest.ids.next());
        let title = issue_title(&issue.title, issue.number);
        let mut record = ItemRecord::new(
            id,
            Some(reference.clone()),
            title.clone(),
            repository,
            run.reader.id,
            now,
        );
        record.source = SourceId::parse(TRACKER_SOURCE).ok();
        let rank = OpenQueue::load(work).await?.place(record.priority)?;
        work.insert_item(run.project, &record).await?;
        let mut state = work
            .item_state(run.project, id)
            .await?
            .ok_or(AppError::NotFound(Missing::Item(id)))?;
        state.rank = rank;
        state.summary = issue_summary(&issue.body);
        work.save_item_state(run.project, &state).await?;
        work.record(
            now,
            EventKind::ItemCreated(ItemCreated {
                item: id,
                external_ref: Some(reference),
                title,
                by: run.reader.id,
                similar_unchecked: None,
            }),
        )
        .await?;
        Ok(())
    }

    /// Marks the item closed or open again as its issue is; a close completes its claim and
    /// tells its holder.
    async fn mark_closed(
        &self,
        work: &mut Work,
        run: &PassRun<'_>,
        record: &mut ItemRecord,
        closed: bool,
        now: OffsetDateTime,
    ) -> Result<(), AppError> {
        let ingest = self.ingest;
        record.closed = closed;
        work.update_item(run.project, record).await?;
        work.record(
            now,
            EventKind::ItemUpdated(ItemUpdated {
                item: record.id,
                by: run.reader.id,
            }),
        )
        .await?;
        if !closed || record.status != ItemStatus::Claimed {
            return Ok(());
        }
        let Some(claim) = work.claim(run.project, record.id).await? else {
            return Ok(());
        };
        let handovers = Handovers {
            ids: &*ingest.ids,
            schemes: &ingest.schemes,
            settings: run.settings,
            now,
        };
        let ending = Ending {
            status: ItemStatus::Done,
            event: EventKind::CompletedByClose(CompletedByClose {
                item: claim.item,
                member: claim.member,
            }),
        };
        end_claim(work, &claim, ending, &handovers).await?;
        tell_holder(
            work,
            &*ingest.ids,
            &ingest.schemes,
            &claim,
            "Done in the tracker",
            |item, title| {
                format!(
                    "work item {item} \"{title}\" was closed on GitHub; the claim on it is done. Its areas are free and the item is done. If the issue is reopened, the item can be claimed again."
                )
            },
            now,
        )
        .await
    }
}

#[async_trait]
impl PassStep for IssuesStep<'_> {
    fn name(&self) -> String {
        format!("issues {}", self.repo)
    }

    async fn run(&self, run: &mut PassRun<'_>) -> StepResult {
        let name = self.name();
        let last = cursor::load(&*self.ingest.store, run.project, &name).await?;
        let Some((issues, next)) = self.listed(run, last.as_ref()).await? else {
            return Ok(());
        };
        let mut oldest_first: Vec<&TrackedIssue> =
            issues.iter().filter(|issue| !issue.pull_request).collect();
        oldest_first.sort_by_key(|issue| (issue.updated_at, issue.number));
        for issue in oldest_first {
            self.apply(run, issue).await?;
        }
        let mut work = Work::begin_unattended(&*self.ingest.store, run.project).await?;
        cursor::keep(&mut work, &name, &next, self.ingest.clock.now()).await?;
        work.commit_quietly().await?;
        Ok(())
    }
}

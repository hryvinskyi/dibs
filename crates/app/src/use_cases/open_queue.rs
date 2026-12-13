//! Placing new items in a project's queue.

use yw_domain::item::{ItemStatus, Priority, Queued, Rank, placement};

use crate::error::AppError;
use crate::work::Work;

/// The project's open items in queue order, by priority and rank, read once to place one new item
/// or a batch of them.
pub(crate) struct OpenQueue {
    items: Vec<(Priority, Rank)>,
}

impl OpenQueue {
    /// Reads the open items of the transaction's project.
    pub(crate) async fn load(work: &mut Work) -> Result<Self, AppError> {
        let project = work.project_id();
        let items = work
            .queue(project)
            .await?
            .into_iter()
            .filter(|queued| queued.status == ItemStatus::Open)
            .map(|queued| (queued.priority, queued.rank))
            .collect();
        Ok(Self { items })
    }

    /// The rank of a new open item of `priority`: after the last open item of the same or a higher
    /// priority, before the one after it. The new item joins the queue, so the next one placed is
    /// placed among it too.
    ///
    /// # Errors
    /// [`AppError::Item`] when the stored ranks are out of order.
    pub(crate) fn place(&mut self, priority: Priority) -> Result<Rank, AppError> {
        let queued: Vec<Queued<'_>> = self
            .items
            .iter()
            .map(|(priority, rank)| Queued {
                priority: *priority,
                rank,
            })
            .collect();
        let (lower, upper) = placement(priority, &queued);
        let rank = Rank::between(lower, upper)?;
        let at = self.items.partition_point(|(_, known)| *known < rank);
        self.items.insert(at, (priority, rank.clone()));
        Ok(rank)
    }
}

//! Placing new items in a project's queue.

use yw_domain::item::{ItemStatus, Priority, Queued, Rank, placement};

use crate::error::AppError;
use crate::work::Work;

/// A project's queue, read once to place one new item or a batch of them: the open items, which
/// decide where a priority ends, and the rank of every item whatever its status, which a new rank
/// must fall between.
pub(crate) struct OpenQueue {
    /// The open items in queue order.
    open: Vec<(Priority, Rank)>,
    /// The rank of every item of the project, in queue order, which is the order of the ranks.
    stored: Vec<Rank>,
}

impl OpenQueue {
    /// Reads the items of the transaction's project.
    pub(crate) async fn load(work: &mut Work) -> Result<Self, AppError> {
        let project = work.project_id();
        let queue = work.queue(project).await?;
        let open = queue
            .iter()
            .filter(|queued| queued.status == ItemStatus::Open)
            .map(|queued| (queued.priority, queued.rank.clone()))
            .collect();
        let stored = queue.into_iter().map(|queued| queued.rank).collect();
        Ok(Self { open, stored })
    }

    /// The rank of a new open item of `priority`: before the open item that follows the last open
    /// item of the same or a higher priority, and after every item, of any status, ranked before
    /// that one. The rank falls strictly between two neighbouring stored ranks, so it is never one
    /// another item holds. The new item joins the queue, so the next one placed is placed among it
    /// too.
    ///
    /// # Errors
    /// [`AppError::Item`] when the stored ranks are out of order.
    pub(crate) fn place(&mut self, priority: Priority) -> Result<Rank, AppError> {
        let queued: Vec<Queued<'_>> = self
            .open
            .iter()
            .map(|(priority, rank)| Queued {
                priority: *priority,
                rank,
            })
            .collect();
        let (_, upper) = placement(priority, &queued);
        let upper = upper.cloned();
        let at = upper.as_ref().map_or(self.stored.len(), |upper| {
            self.stored.partition_point(|known| known < upper)
        });
        let lower = at.checked_sub(1).and_then(|below| self.stored.get(below));
        let rank = Rank::between(lower, upper.as_ref())?;
        self.stored.insert(at, rank.clone());
        let at_open = self.open.partition_point(|(_, known)| *known < rank);
        self.open.insert(at_open, (priority, rank.clone()));
        Ok(rank)
    }
}

//! The steps the store runs once, after the migrations, on rows a migration cannot work out by
//! itself in SQL. A migration names a step as pending in `store_steps`; opening the store runs
//! every pending step it knows, each in its own transaction with the mark that it is done.

use async_trait::async_trait;

use yw_app::ports::StoreResult;
use yw_domain::item::Rank;

use crate::SqliteTx;
use crate::codec::{Fields, int};
use crate::error::corrupt;
use crate::rows::events::event;

/// A step the store runs once on the rows it finds.
#[async_trait]
trait StoreStep: Sync {
    /// The name a migration marks it pending by.
    fn name(&self) -> &'static str;
    /// Runs it inside the transaction.
    async fn run(&self, tx: &mut SqliteTx) -> StoreResult<()>;
}

/// Every step the store knows.
static STEPS: &[&dyn StoreStep] = &[&WorkItems];

/// How many events one read of the log takes.
const PAGE: i64 = 500;

impl SqliteTx {
    /// The names of the steps a migration marked pending.
    pub(crate) async fn pending_steps(&mut self) -> StoreResult<Vec<String>> {
        let statement = sqlx::query("SELECT name FROM store_steps WHERE done = 0 ORDER BY name");
        self.all(statement)
            .await?
            .iter()
            .map(|row| Fields::of(row, "store_steps").text("name"))
            .collect()
    }

    /// Runs the step of this name, when the store knows it, and marks it done.
    pub(crate) async fn run_step(&mut self, name: &str) -> StoreResult<()> {
        let Some(step) = STEPS.iter().find(|step| step.name() == name) else {
            return Ok(());
        };
        step.run(self).await?;
        self.run(
            sqlx::query("UPDATE store_steps SET done = 1 WHERE name = ?1").bind(name.to_owned()),
        )
        .await?;
        Ok(())
    }
}

/// Ranks the items stored before items had ranks, in the order the ready list gave them (by
/// priority, then id), and sorts the events stored before into those the retention keeps,
/// indexing each by the items it names.
struct WorkItems;

#[async_trait]
impl StoreStep for WorkItems {
    fn name(&self) -> &'static str {
        "work_items"
    }

    async fn run(&self, tx: &mut SqliteTx) -> StoreResult<()> {
        rank_items(tx).await?;
        sort_events(tx).await
    }
}

async fn rank_items(tx: &mut SqliteTx) -> StoreResult<()> {
    let rows = tx
        .all(sqlx::query(
            "SELECT project_id, id FROM items ORDER BY project_id, priority, id",
        ))
        .await?;
    let mut queues: Vec<(i64, Vec<i64>)> = Vec::new();
    for row in &rows {
        let f = Fields::of(row, "items");
        let (project, id) = (f.int("project_id")?, f.int("id")?);
        match queues.last_mut() {
            Some((last, ids)) if *last == project => ids.push(id),
            _ => queues.push((project, vec![id])),
        }
    }
    for (project, ids) in queues {
        let mut ranks = Vec::with_capacity(ids.len());
        spread(None, None, ids.len(), &mut ranks)?;
        for (id, rank) in ids.into_iter().zip(ranks) {
            tx.run(
                sqlx::query("UPDATE items SET rank = ?3 WHERE project_id = ?1 AND id = ?2")
                    .bind(project)
                    .bind(id)
                    .bind(rank.as_str().to_owned()),
            )
            .await?;
        }
    }
    Ok(())
}

/// `count` ranks between `lower` and `upper`, in order, each placed by halving the gap left, so
/// the keys stay as short as the count allows.
fn spread(
    lower: Option<&Rank>,
    upper: Option<&Rank>,
    count: usize,
    ranks: &mut Vec<Rank>,
) -> StoreResult<()> {
    if count == 0 {
        return Ok(());
    }
    let middle = Rank::between(lower, upper).map_err(|error| corrupt(error.to_string()))?;
    let before = count / 2;
    spread(lower, Some(&middle), before, ranks)?;
    ranks.push(middle.clone());
    spread(Some(&middle), upper, count - before - 1, ranks)
}

async fn sort_events(tx: &mut SqliteTx) -> StoreResult<()> {
    let mut after = 0_i64;
    loop {
        let rows = tx
            .all(
                sqlx::query(
                    "SELECT id, project_id, kind, payload, at FROM events \
                     WHERE id > ?1 ORDER BY id LIMIT ?2",
                )
                .bind(after)
                .bind(PAGE),
            )
            .await?;
        let Some(last) = rows.last() else {
            return Ok(());
        };
        after = Fields::of(last, "events").int("id")?;
        for row in &rows {
            let event = event(row)?;
            let project = int(event.project.get())?;
            if event.kind.kept() {
                tx.run(
                    sqlx::query("UPDATE events SET kept = 1 WHERE id = ?1")
                        .bind(int(event.id.get())?),
                )
                .await?;
            }
            tx.index_event(project, event.id, &event.kind).await?;
        }
    }
}

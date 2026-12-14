//! A member writing a note on an item.

use std::sync::Arc;

use yw_domain::ids::{ItemId, NoteId};
use yw_domain::item::{Note, NoteText};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{Clock, EventNotifier, IdGen, Store};
use crate::records::SourceKey;
use crate::work::Work;

/// The note a member writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddNoteInput {
    /// The item.
    pub item: ItemId,
    /// What it says.
    pub text: NoteText,
    /// Whether it is also posted on the item's issue in the tracker.
    pub publish: bool,
    /// The key of a scripted note, so that sending it again answers the note it made; admins
    /// only.
    pub source_key: Option<SourceKey>,
}

/// The note stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteMade {
    /// The note.
    pub note: Note,
    /// Whether it was stored before, under the key the request gave.
    pub existing: bool,
}

/// Writes a note on an item. A note sent with a key the project already stores answers that
/// note and changes nothing.
pub struct AddNote {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    notifier: Arc<dyn EventNotifier>,
}

impl AddNote {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ids: deps.ids.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// Writes the note.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration, or for a key given by a member who is not an
    /// admin; [`AppError::NotFound`] for an unknown item; [`AppError::Store`] when the store
    /// fails.
    pub async fn execute(&self, actor: &Actor, input: AddNoteInput) -> Result<NoteMade, AppError> {
        actor.require_person()?;
        if input.source_key.is_some() {
            actor.require_admin()?;
        }
        let now = self.clock.now();
        let project = actor.project;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        if let Some(key) = &input.source_key
            && let Some(note) = work.note_by_source_key(project, key).await?
        {
            return Ok(NoteMade {
                note,
                existing: true,
            });
        }
        let item = work.aggregate(input.item).await?;
        let id = NoteId(self.ids.next());
        let (note, events) = item.add_note(id, input.text, input.publish, actor.member, now);
        work.insert_note(project, &note, input.source_key.as_ref())
            .await?;
        for event in events {
            work.record(now, event).await?;
        }
        work.commit(&*self.notifier).await?;
        Ok(NoteMade {
            note,
            existing: false,
        })
    }
}

//! Creating a work item, or finding the one its reference or import key already names.

use std::sync::Arc;

use yw_domain::event::{EventKind, ItemCreated};
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::ItemId;
use yw_domain::item::{
    ExternalRef, Listed, NameList, Priority, Severity, Summary, Title, decide_create_item,
};
use yw_domain::ref_scheme::RefSchemeRegistry;
use yw_domain::settings::ItemLists;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, Missing};
use crate::named::{NamedItem, Names};
use crate::ports::{Clock, EventNotifier, IdGen, Store};
use crate::records::{ItemRecord, SourceKey};
use crate::use_cases::open_queue::OpenQueue;
use crate::work::Work;

/// The item to create, the names of its listed fields as a person gives them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateItemInput {
    /// Its reference in an outside tracker; an item without one is local.
    pub external_ref: Option<ExternalRef>,
    /// Its title.
    pub title: Title,
    /// How soon it should be done; the default priority when `None`. It decides where the item
    /// is placed in the queue.
    pub priority: Option<Priority>,
    /// How severe the problem is.
    pub severity: Option<Severity>,
    /// Its module, one of those the project's settings list.
    pub module: Option<String>,
    /// Where its symptom was reported, one of the environments the project's settings list.
    pub environment: Option<String>,
    /// The kind of work it is, one of those the project's settings list.
    pub work_type: Option<String>,
    /// What it is about; empty for none.
    pub summary: Summary,
    /// The key of the scripted write that creates it, which only an admin gives: the item a key
    /// was given to is answered as it is, so a script run twice creates each item once.
    pub import_key: Option<SourceKey>,
}

impl CreateItemInput {
    /// An item with this reference and title and nothing else set.
    pub fn new(external_ref: Option<ExternalRef>, title: Title) -> Self {
        Self {
            external_ref,
            title,
            priority: None,
            severity: None,
            module: None,
            environment: None,
            work_type: None,
            summary: Summary::default(),
            import_key: None,
        }
    }
}

/// The item the reference or the import key names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatedItem {
    /// The item, with its local id and its creator's handle.
    pub item: NamedItem,
    /// Whether this call created it, rather than finding it.
    pub created: bool,
}

/// Creates a work item. Idempotent on the import key and the reference: an item that exists with
/// the same import key, or else the same reference, is returned as it is, so a client resolves a
/// reference to its local id by creating it. A person's item in a repository the project does not
/// list is refused; the importer's is accepted. A new item is placed in the queue after the last
/// open item of the same or a higher priority, and before the next.
pub struct CreateItem {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    notifier: Arc<dyn EventNotifier>,
    hot_rules: Arc<HotRuleRegistry>,
    ref_schemes: Arc<RefSchemeRegistry>,
}

impl CreateItem {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ids: deps.ids.clone(),
            notifier: deps.notifier.clone(),
            hot_rules: deps.hot_rules.clone(),
            ref_schemes: deps.ref_schemes.clone(),
        }
    }

    /// Creates the item, or finds it.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an import key given by anyone but an admin;
    /// [`AppError::Create`] for a person naming an unlisted repository; [`AppError::Item`] for a
    /// listed field naming what the project's list does not hold; [`AppError::Store`] when the
    /// store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: CreateItemInput,
    ) -> Result<CreatedItem, AppError> {
        if input.import_key.is_some() {
            actor.require_admin()?;
        }
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        if let Some(found) = existing(&mut work, &input).await? {
            let item = Names::load(&mut work).await?.item(found)?;
            return Ok(CreatedItem {
                item,
                created: false,
            });
        }
        let settings = work.project_settings(&self.hot_rules).await?;
        let repository = decide_create_item(
            input.external_ref.as_ref(),
            actor.role,
            &settings,
            &self.ref_schemes,
        )?;
        let lists = settings.lists();
        let module = listed(input.module.as_deref(), lists)?;
        let environment = listed(input.environment.as_deref(), lists)?;
        let work_type = listed(input.work_type.as_deref(), lists)?;
        let mut item = ItemRecord::new(
            ItemId(self.ids.next()),
            input.external_ref,
            input.title,
            repository,
            actor.member,
            now,
        );
        if let Some(priority) = input.priority {
            item.priority = priority;
        }
        let rank = OpenQueue::load(&mut work).await?.place(item.priority)?;
        work.insert_item(actor.project, &item).await?;
        let mut state = work
            .item_state(actor.project, item.id)
            .await?
            .ok_or(AppError::NotFound(Missing::Item(item.id)))?;
        state.rank = rank;
        state.severity = input.severity;
        state.module = module;
        state.environment = environment;
        state.work_type = work_type;
        state.summary = input.summary;
        work.save_item_state(actor.project, &state).await?;
        if let Some(key) = &input.import_key {
            work.set_item_import_key(actor.project, item.id, key)
                .await?;
        }
        work.record(
            now,
            EventKind::ItemCreated(ItemCreated {
                item: item.id,
                external_ref: item.external_ref.clone(),
                title: item.title.clone(),
                by: actor.member,
            }),
        )
        .await?;
        let item = Names::load(&mut work).await?.item(item)?;
        work.commit(&*self.notifier).await?;
        Ok(CreatedItem {
            item,
            created: true,
        })
    }
}

/// The stored item the input's import key was given to, or else the one of its reference.
async fn existing(
    work: &mut Work,
    input: &CreateItemInput,
) -> Result<Option<ItemRecord>, AppError> {
    let project = work.project_id();
    if let Some(key) = &input.import_key
        && let Some(id) = work.item_by_import_key(project, key).await?
    {
        return Ok(work.item(project, id).await?);
    }
    match &input.external_ref {
        Some(reference) => Ok(work.item_by_ref(project, reference).await?),
        None => Ok(None),
    }
}

/// A name given for a listed field, as a name of its list.
fn listed<L: NameList>(
    name: Option<&str>,
    lists: &ItemLists,
) -> Result<Option<Listed<L>>, AppError> {
    name.map(|name| Listed::parse(name, lists))
        .transpose()
        .map_err(AppError::from)
}

#[cfg(test)]
mod tests {
    use yw_domain::item::{ItemRepository, ItemStatus};
    use yw_domain::repo::{RemoteUrl, RepoId};

    use super::*;
    use crate::use_cases::testing::Env;

    const TWO_REPOS: &str = r#"{"repos":[
        {"id":"api","remote":"https://github.com/acme/api.git",
         "areas":[{"name":"billing","paths":["src/billing/**"]}]},
        {"id":"web","remote":"git@github.com:acme/web.git"}
    ]}"#;

    fn input(reference: Option<&str>, title: &str) -> CreateItemInput {
        CreateItemInput::new(
            reference.map(|r| ExternalRef::parse(r).unwrap()),
            Title::parse(title).unwrap(),
        )
    }

    #[tokio::test]
    async fn an_item_is_created_open_and_announced() {
        let env = Env::new().await;
        let before = env.events().await.len();
        let created = CreateItem::new(&env.deps)
            .execute(
                &env.bob.actor,
                input(Some("gh:acme/widgets#42"), "Fix the invoice total"),
            )
            .await
            .unwrap();
        assert!(created.created);
        assert_eq!(created.item.item.status, ItemStatus::Open);
        assert_eq!(created.item.item.created_by, env.bob.actor.member);
        assert_eq!(created.item.created_by.as_str(), "bob");
        assert_eq!(
            env.kinds_after(before).await,
            [EventKind::ItemCreated(ItemCreated {
                item: created.item.item.id,
                external_ref: created.item.item.external_ref.clone(),
                title: created.item.item.title.clone(),
                by: env.bob.actor.member,
            })]
        );
        let last = env.events().await.last().unwrap().id;
        assert_eq!(
            env.fakes.notifier.calls().last(),
            Some(&(env.project, last))
        );
    }

    #[tokio::test]
    async fn the_same_reference_finds_the_same_item_and_appends_nothing() {
        let env = Env::new().await;
        let create = CreateItem::new(&env.deps);
        let first = create
            .execute(&env.bob.actor, input(Some("gh:acme/widgets#42"), "One"))
            .await
            .unwrap();
        let events = env.events().await.len();
        let again = create
            .execute(&env.alice.actor, input(Some("gh:acme/widgets#42"), "Two"))
            .await
            .unwrap();
        assert!(!again.created);
        assert_eq!(again.item, first.item);
        assert_eq!(env.events().await.len(), events);
    }

    #[tokio::test]
    async fn local_items_are_always_new() {
        let env = Env::new().await;
        let create = CreateItem::new(&env.deps);
        let a = create
            .execute(&env.bob.actor, input(None, "A"))
            .await
            .unwrap();
        let b = create
            .execute(&env.bob.actor, input(None, "A"))
            .await
            .unwrap();
        assert_ne!(a.item.item.id, b.item.item.id);
        assert_eq!(a.item.item.repository, ItemRepository::Unnamed);
    }

    #[tokio::test]
    async fn a_reference_names_its_listed_repository() {
        let env = Env::with_settings(TWO_REPOS).await;
        let created = CreateItem::new(&env.deps)
            .execute(&env.bob.actor, input(Some("gh:acme/web#12"), "Checkout"))
            .await
            .unwrap();
        assert_eq!(
            created.item.item.repository,
            ItemRepository::Listed(RepoId::parse("web").unwrap())
        );
    }

    #[tokio::test]
    async fn a_person_is_refused_an_unlisted_repository_and_the_importer_is_not() {
        let env = Env::with_settings(TWO_REPOS).await;
        let create = CreateItem::new(&env.deps);
        let before = env.events().await.len();
        let refused = create
            .execute(&env.bob.actor, input(Some("gh:acme/serch#3"), "Typo"))
            .await
            .unwrap_err();
        assert_eq!(refused.code(), "unlisted_repository");
        assert_eq!(env.events().await.len(), before);
        let imported = create
            .execute(&env.importer, input(Some("gh:acme/search#3"), "Blocker"))
            .await
            .unwrap();
        assert_eq!(
            imported.item.item.repository,
            ItemRepository::Unlisted(RemoteUrl::parse("github.com/acme/search").unwrap())
        );
    }
}

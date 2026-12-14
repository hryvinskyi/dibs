//! `GET /ui/items/{id}`: an item's page, read-only — the fields and the stage, whether it is
//! published, the claim that holds it, its summary, holds, links, pull requests, branches, evidence
//! and notes, and its history a page at a time, newest first, by the cursor the API pages with.
//!
//! Everything is read through the use cases the API's item and history routes call. An address
//! whose segment does not read as a work item, or names an item the project does not have, answers
//! `404` with the whole page saying so.

mod history;
mod holds;
mod links;
mod view;

use askama::Template;
use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::Deserialize;

use yw_app::AppError;
use yw_app::paging::{HistoryCursor, Page, PageSize};
use yw_app::use_cases::{HistoryPage, ItemContext, ItemContextInput, ItemView as ItemWithClaim};
use yw_domain::ids::ItemId;
use yw_domain::item::ExternalRef;

use crate::error::ApiError;
use crate::fields::item_in_path;
use crate::http::AppState;
use crate::ui::item::history::HistoryView;
use crate::ui::item::view::ItemPageView;
use crate::ui::links::{LinkContext, Place, places};
use crate::ui::render::html;
use crate::ui::session::{PageSession, UiSession};
use crate::ui::shell::{self, Here, Screen, ShellView};
use crate::ui::signed_page;

/// The most bytes of note text the page holds.
const NOTES_BUDGET: usize = 64 * 1024;

#[derive(Template)]
#[template(path = "screens/item.html")]
struct ItemPage {
    shell: ShellView,
    body: Body,
}

/// What the page shows.
#[derive(Debug)]
enum Body {
    /// The item.
    Item(Box<ItemPageView>),
    /// That the address names no item.
    Gone,
}

/// The query of the page's address as it arrives.
#[derive(Debug, Default, Deserialize)]
pub struct RawQuery {
    cursor: Option<String>,
}

/// What the use cases answered about one item.
struct Read {
    claim: ItemWithClaim,
    context: ItemContext,
    history: HistoryPage,
    /// The items its holds and links name, with their references.
    related: Vec<(ItemId, Option<ExternalRef>)>,
}

/// The item's page.
///
/// # Errors
/// The answer for a use case's failure.
pub async fn page(
    State(state): State<AppState>,
    PageSession(session): PageSession,
    here: Here,
    path: Result<Path<String>, PathRejection>,
    query: Result<Query<RawQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    let id = path
        .ok()
        .and_then(|Path(segment)| item_in_path(&segment).ok());
    let cursor = query
        .ok()
        .and_then(|Query(raw)| raw.cursor)
        .and_then(|text| HistoryCursor::parse(&text).ok());
    let (shell, loaded, _) = shell::load(&state, &session, Screen::Item, &here).await?;
    let read = match id {
        Some(id) => read(&state, &session, id, cursor).await?,
        None => None,
    };
    let (body, status) = match read {
        Some(read) => {
            let links = LinkContext::new(
                loaded.me.settings.clone(),
                state.ref_schemes.clone(),
                state.forges.clone(),
                read.related
                    .iter()
                    .map(|(id, reference)| (*id, reference.clone(), Place::Item))
                    .chain(places(&loaded.status)),
            );
            let history = HistoryView::of(
                &read.history,
                read.context.state.id,
                cursor.is_some(),
                loaded.now,
            );
            let view =
                ItemPageView::of(&read.context, read.claim.claim.as_ref(), &links, loaded.now);
            (
                Body::Item(Box::new(view.with_history(history))),
                StatusCode::OK,
            )
        }
        None => (Body::Gone, StatusCode::NOT_FOUND),
    };
    let page = ItemPage { shell, body };
    Ok(signed_page(&session, html(status, &page)))
}

/// What the use cases answer about the item `id`, or nothing when the project has no such item.
///
/// # Errors
/// The answer for a use case's failure.
async fn read(
    state: &AppState,
    session: &UiSession,
    id: ItemId,
    cursor: Option<HistoryCursor>,
) -> Result<Option<Read>, ApiError> {
    let actor = session.actor();
    let Some(claim) = shown(state.app.get_item.execute(actor, id).await)? else {
        return Ok(None);
    };
    let context = state
        .app
        .item_context
        .execute(
            actor,
            ItemContextInput {
                item: id,
                notes_budget: NOTES_BUDGET,
            },
        )
        .await?;
    let page = match cursor {
        Some(cursor) => Page::after(cursor, PageSize::default()),
        None => Page::first(PageSize::default()),
    };
    let history = state.app.item_history.execute(actor, id, page).await?;
    let mut related = Vec::new();
    for other in view::related(&context) {
        if let Some(named) = shown(state.app.get_item.execute(actor, other).await)? {
            related.push((other, named.item.item.external_ref));
        }
    }
    Ok(Some(Read {
        claim,
        context,
        history,
        related,
    }))
}

/// What a read answered, or nothing for an item the project does not have.
///
/// # Errors
/// The answer for every other failure.
fn shown<T>(answer: Result<T, AppError>) -> Result<Option<T>, ApiError> {
    match answer {
        Ok(value) => Ok(Some(value)),
        Err(AppError::NotFound(_)) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

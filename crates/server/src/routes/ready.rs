//! `GET /v1/ready`: the work the caller can pick up now, page by page.

use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::Deserialize;

use yw_app::paging::QueueCursor;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::http::AppState;
use crate::routes::pages::{asked, fitted};
use crate::versions::ClientReads;
use crate::views::items::{LIST_ANSWER_LIMIT, ReadyPageView};
use crate::views::{ReadyView, reply};

/// The query of `GET /v1/ready`.
#[derive(Deserialize)]
pub struct ReadyQuery {
    limit: Option<String>,
    cursor: Option<String>,
}

/// The ready list as the caller sees it — open items nobody holds live, nothing blocks or holds,
/// and whose hinted areas no other member holds, in queue order. A request that asks for no page
/// (no `limit`, no `cursor`) from a caller that does not read pages is answered the whole list and
/// every other open item, as `{ "ready": [...], "excluded": [...] }`. Otherwise page by page: `limit` ready
/// items (20 unless asked, at most 100) after `cursor`, and beside them the other open items among
/// them with the reasons they are not ready (on the last page, every one left). A page never holds
/// more than 16 KiB: it leaves out the last of the items that are not ready first and counts them,
/// then holds fewer ready items and says `shrunk: true`. Every role may read it.
///
/// # Errors
/// `invalid_request` naming `limit` or `cursor`; the answer for the use case's failure.
pub async fn list(
    State(state): State<AppState>,
    Authed(actor): Authed,
    reads: ClientReads,
    query: Result<Query<ReadyQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    let Query(query) = query?;
    if !reads.reads_pages() && query.limit.is_none() && query.cursor.is_none() {
        let whole = state.app.ready.execute(&actor).await?;
        return Ok(reply(StatusCode::OK, &ReadyView::of(whole)));
    }
    let page = asked(
        query.limit.as_deref(),
        query.cursor.as_deref(),
        QueueCursor::parse,
    )?;
    let ready = &state.app.ready;
    let actor = &actor;
    let answer = fitted(page, LIST_ANSWER_LIMIT, move |page| async move {
        ready.page(actor, page).await.map(ReadyPageView::of)
    })
    .await?;
    Ok(reply(StatusCode::OK, &answer))
}

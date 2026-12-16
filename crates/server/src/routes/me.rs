//! `GET /v1/me`: the caller, their project, and its settings.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;
use time::OffsetDateTime;

use yw_domain::project::ProjectSlug;
use yw_domain::repo::{RemoteUrl, RepoId};
use yw_domain::settings::SettingsDocument;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::http::AppState;
use crate::versions::ClientReads;
use crate::views::{MemberView, reply};

#[derive(Serialize)]
struct MeAnswer {
    member: MemberView,
    project: ProjectView,
    repos: Vec<RepoView>,
    settings: SettingsDocument,
}

#[derive(Serialize)]
struct ProjectView {
    slug: ProjectSlug,
    #[serde(skip_serializing_if = "Option::is_none")]
    moved: Option<MovedView>,
}

/// That the project moved to another server, and where when the operator said so.
#[derive(Serialize)]
struct MovedView {
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    at: OffsetDateTime,
    #[serde(skip_serializing_if = "Option::is_none")]
    to: Option<String>,
}

/// A repository a checkout's configuration may name; the one repository of a project that lists
/// none has no remote.
#[derive(Serialize)]
struct RepoView {
    id: RepoId,
    remote: Option<RemoteUrl>,
}

/// Answers who the caller is: their member record, their project's slug, the repositories a
/// checkout may name, and the settings in their normal form, which parse back to the same settings,
/// as far as the caller's client can read them.
///
/// # Errors
/// The answer for the use case's failure.
pub async fn me(
    State(state): State<AppState>,
    Authed(actor): Authed,
    reads: ClientReads,
) -> Result<Response, ApiError> {
    let view = state.app.me.execute(&actor).await?;
    let answer = MeAnswer {
        member: MemberView::of(&view.member),
        project: ProjectView {
            slug: view.project.slug,
            moved: view.project.moved.map(|moved| MovedView {
                at: moved.at,
                to: moved.to.map(|address| address.as_str().to_owned()),
            }),
        },
        repos: view
            .settings
            .repos()
            .iter()
            .map(|repo| RepoView {
                id: repo.id.clone(),
                remote: repo.remote.clone(),
            })
            .collect(),
        settings: reads.settings(&view.settings),
    };
    Ok(reply(StatusCode::OK, &answer))
}

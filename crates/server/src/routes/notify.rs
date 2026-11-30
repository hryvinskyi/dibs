//! `GET /v1/me/notify`, `PUT` and `DELETE /v1/me/notify/{kind}` and `POST /v1/me/notify/confirm`:
//! the caller's own outside channels, which dibs tells them through when something waits for them
//! and none of their sessions showed it. For people only.

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};

use dibs_domain::notify::ChannelKind;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::required;
use crate::http::AppState;
use crate::views::notify::{ChannelLineView, ChannelSetView};
use crate::views::reply;

/// The kind of channel a path segment names. Text that is no kind names no channel.
fn kind_in_path(path: Result<Path<String>, PathRejection>) -> Result<ChannelKind, ApiError> {
    let Path(text) = path?;
    ChannelKind::parse(&text).map_err(|_| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "not_found",
            "there is no such kind of channel; a channel is slack, telegram or email",
        )
    })
}

#[derive(Serialize)]
struct ListAnswer {
    channels: Vec<ChannelLineView>,
}

/// Every kind the server offers and every kind the caller has a channel of, ordered by kind, each
/// with where it stands.
///
/// # Errors
/// `forbidden` for an integration.
pub async fn list(
    State(state): State<AppState>,
    Authed(actor): Authed,
) -> Result<Response, ApiError> {
    let channels = state.app.manage_channels.list(&actor).await?;
    Ok(reply(
        StatusCode::OK,
        &ListAnswer {
            channels: channels.into_iter().map(ChannelLineView::of).collect(),
        },
    ))
}

/// The body of `PUT /v1/me/notify/{kind}`.
#[derive(Deserialize)]
pub struct SetBody {
    address: Option<String>,
}

/// Sets the caller's channel of the kind to the address given, or, for a chat linked through the
/// bot, to none, and hands out its code: to the address, or in the answer with the bot's name.
///
/// # Errors
/// `not_found` for a kind that is none; `channel_unavailable` (`409`) for a kind the server has no
/// bot or mail account for; `channel_address_invalid` (`422`) for an address that is none of the
/// kind; `code_too_soon` (`429`, details: `retry_at`) within a minute of the last code of the
/// kind; `channel_unreachable` (`422`) when the code did not go out; `forbidden` for an
/// integration.
pub async fn set(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    body: Result<Json<SetBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let kind = kind_in_path(path)?;
    let Json(body) = body?;
    let set = state
        .app
        .manage_channels
        .set(&actor, kind, body.address.as_deref())
        .await?;
    Ok(reply(StatusCode::OK, &ChannelSetView::of(set)))
}

/// The body of `POST /v1/me/notify/confirm`.
#[derive(Deserialize)]
pub struct ConfirmBody {
    code: Option<String>,
}

#[derive(Serialize)]
struct ConfirmAnswer {
    kind: ChannelKind,
    state: &'static str,
}

/// Confirms the caller's pending channel whose code this is.
///
/// # Errors
/// `invalid_request` without a `code`; `nothing_to_confirm` (`404`) when no channel of the caller
/// waits for a code; `confirm_wrong` (`422`, details: `left`) for a code that matches none;
/// `confirm_exhausted` (`422`) when that used the last try; `confirm_expired` (`422`);
/// `forbidden` for an integration.
pub async fn confirm(
    State(state): State<AppState>,
    Authed(actor): Authed,
    body: Result<Json<ConfirmBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(body) = body?;
    let code = required("code", body.code)?;
    let confirmed = state.app.manage_channels.confirm(&actor, &code).await?;
    Ok(reply(
        StatusCode::OK,
        &ConfirmAnswer {
            kind: confirmed.kind,
            state: "confirmed",
        },
    ))
}

/// Removes the caller's channel of the kind, if they have one, and everything that waited to be
/// sent there.
///
/// # Errors
/// `not_found` for a kind that is none; `forbidden` for an integration.
pub async fn remove(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ApiError> {
    let kind = kind_in_path(path)?;
    state.app.manage_channels.remove(&actor, kind).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

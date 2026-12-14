//! `PUT`, `GET` and `DELETE /v1/tracker/token` and `GET /v1/tracker/tokens`: the caller's own
//! GitHub token, which yw acts on GitHub with in their name, and, for an admin, where every
//! member's stands. The token travels only in the body of `PUT`, as plain text, and is never in an
//! answer or the log.

use axum::body::Bytes;
use axum::extract::State;
use axum::extract::rejection::BytesRejection;
use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;

use yw_app::tracker_token::TrackerToken;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::http::AppState;
use crate::views::reply;
use crate::views::tracker::{TokenLineView, TokenStatusView};

/// The most a body of `PUT /v1/tracker/token` holds, in bytes.
pub const TOKEN_BODY_LIMIT: usize = 1024;

#[derive(Serialize)]
struct StatusAnswer {
    token: TokenStatusView,
}

/// The token the body is. The body is never quoted back nor logged, whatever is wrong with it.
fn token_of(body: Result<Bytes, BytesRejection>) -> Result<TrackerToken, ApiError> {
    let body = body.map_err(|rejection| {
        if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
            ApiError::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "body_too_large",
                "the body is larger than a token; send the token alone, as plain text",
            )
        } else {
            invalid_body()
        }
    })?;
    TrackerToken::from_bytes(&body).map_err(|_| invalid_body())
}

fn invalid_body() -> ApiError {
    ApiError::new(
        StatusCode::BAD_REQUEST,
        "invalid_token_body",
        "the body is not a token; send the token alone, as plain text",
    )
}

/// Stores the token in the body as the caller's, once GitHub says whose it is, in place of the one
/// they had; answers where it stands.
///
/// # Errors
/// `invalid_token_body` (`400`) for a body that is not a token alone; `body_too_large` (`413`);
/// `tracker_off` (`409`) when the server keeps no tokens; `token_refused` (`422`) for a token
/// GitHub refuses; `tracker_unavailable` (`503`) when GitHub cannot be reached;
/// `token_scope_missing` (`422`, details: `missing`) for a token that lacks `repo` or `project`;
/// `token_login_taken` (`409`, details: `login`) for a login another member stores or is known
/// by; `token_login_mismatch` (`409`, details: `login`) for a login other than the caller's;
/// `forbidden` for an integration. Nothing is stored on any of them.
pub async fn set(
    State(state): State<AppState>,
    Authed(actor): Authed,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, ApiError> {
    let token = token_of(body)?;
    let status = state.app.set_tracker_token.execute(&actor, token).await?;
    Ok(reply(
        StatusCode::OK,
        &StatusAnswer {
            token: TokenStatusView::of(status),
        },
    ))
}

/// Where the caller's token stands.
///
/// # Errors
/// `tracker_off` (`409`) when the server keeps no tokens; `forbidden` for an integration.
pub async fn status(
    State(state): State<AppState>,
    Authed(actor): Authed,
) -> Result<Response, ApiError> {
    let status = state.app.tracker_token_status.execute(&actor).await?;
    Ok(reply(
        StatusCode::OK,
        &StatusAnswer {
            token: TokenStatusView::of(status),
        },
    ))
}

#[derive(Serialize)]
struct ClearAnswer {
    removed: bool,
}

/// Deletes the caller's token; answers whether there was one.
///
/// # Errors
/// `tracker_off` (`409`) when the server keeps no tokens; `forbidden` for an integration.
pub async fn clear(
    State(state): State<AppState>,
    Authed(actor): Authed,
) -> Result<Response, ApiError> {
    let removed = state.app.clear_tracker_token.execute(&actor).await?;
    Ok(reply(StatusCode::OK, &ClearAnswer { removed }))
}

#[derive(Serialize)]
struct ListAnswer {
    members: Vec<TokenLineView>,
}

/// Every person of the project by handle, with the login their token signs in as and whether it
/// is usable.
///
/// # Errors
/// `tracker_off` (`409`) when the server keeps no tokens; `forbidden` unless the caller is an
/// admin.
pub async fn list(
    State(state): State<AppState>,
    Authed(actor): Authed,
) -> Result<Response, ApiError> {
    let lines = state.app.list_tracker_tokens.execute(&actor).await?;
    Ok(reply(
        StatusCode::OK,
        &ListAnswer {
            members: lines.into_iter().map(TokenLineView::of).collect(),
        },
    ))
}

//! The HTTP client every HTTP channel sends with, and the failure a call that got no answer is.

use std::time::Duration;

use reqwest::redirect::Policy;

use dibs_app::ports::{FailureReason, SendFailure};

use crate::{NotifyError, install_crypto_provider, transient};

/// The longest a connection may take to open.
pub(crate) const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);

/// The longest a whole call may take, kept below the 10 seconds a request to the server may take,
/// since a confirmation code is sent inside one.
pub(crate) const TOTAL_TIMEOUT: Duration = Duration::from_secs(8);

/// What the client says it is.
const USER_AGENT: &str = concat!("dibs/", env!("CARGO_PKG_VERSION"));

/// A client that waits at most [`CONNECT_TIMEOUT`] to connect and [`TOTAL_TIMEOUT`] in all, and
/// follows no redirect.
///
/// # Errors
/// [`NotifyError::HttpClient`] when the client cannot be set up.
pub(crate) fn client() -> Result<reqwest::Client, NotifyError> {
    install_crypto_provider();
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(TOTAL_TIMEOUT)
        .redirect(Policy::none())
        .build()
        .map_err(|_| NotifyError::HttpClient)
}

/// The address `api` names, without a trailing slash, so a method's path appended to it starts
/// with its own.
///
/// # Errors
/// [`NotifyError::Api`] when it is not an `http://` or `https://` URL.
pub(crate) fn api_base(api: &str) -> Result<String, NotifyError> {
    let url = reqwest::Url::parse(api).map_err(|_| NotifyError::Api)?;
    if !matches!(url.scheme(), "http" | "https") || url.cannot_be_a_base() {
        return Err(NotifyError::Api);
    }
    Ok(api.trim_end_matches('/').to_owned())
}

/// The failure of a call that got no whole answer: a timeout, or a connection that was refused or
/// broke. The error itself is dropped here, as its text may hold the request's URL.
pub(crate) fn no_answer(error: &reqwest::Error) -> SendFailure {
    if error.is_timeout() {
        transient(FailureReason::Timeout)
    } else {
        transient(FailureReason::Refused)
    }
}

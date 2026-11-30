//! Why an adapter could not be built from its configuration.

use thiserror::Error;

/// Why an adapter could not be built. No variant quotes a configured value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum NotifyError {
    /// The HTTP client could not be set up.
    #[error("the HTTP client of a notification channel could not be set up")]
    HttpClient,
    /// The API address is not an `http://` or `https://` URL.
    #[error("the API address of a notification channel is an http:// or https:// URL")]
    Api,
    /// The sender of the mails is not a mailbox.
    #[error(
        "the sender of the mails is an address like dibs@example.com or dibs <dibs@example.com>"
    )]
    Sender,
    /// The TLS settings of the mail server could not be set up.
    #[error("the TLS settings of the mail server could not be set up")]
    Tls,
}

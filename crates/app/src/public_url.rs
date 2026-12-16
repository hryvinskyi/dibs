//! The address people open a yw server at.

use std::fmt;

use thiserror::Error;

#[cfg(test)]
mod tests;

/// The address members open yw at: `https://` and a host, or `http://` for a loopback host
/// (`localhost`, `127.0.0.1`, `[::1]`), with a port if any, no path but `/`, no query and no
/// fragment. It is kept without a trailing slash, so a path appended to it starts with its own.
#[derive(Clone, PartialEq, Eq)]
pub struct PublicUrl(String);

/// Why a text is not a public address, one rule per variant. None quotes the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum PublicUrlError {
    /// It starts with neither `https://` nor `http://`.
    #[error("the public address starts with https://, or with http:// for a loopback host")]
    Scheme,
    /// It is `http://` for a host other than a loopback one.
    #[error("the public address uses http:// only for localhost, 127.0.0.1 or [::1]; use https://")]
    NotLoopback,
    /// It names no host, or a host with a space or a control character.
    #[error("the public address names a host, like https://yw.example.com")]
    Host,
    /// It has a path other than `/`, a query or a fragment.
    #[error("the public address is the scheme and host only, with no path, query or fragment")]
    Path,
}

/// The hosts `http://` is accepted for: the machine itself, which nobody can listen in on.
const LOOPBACK_HOSTS: [&str; 3] = ["localhost", "127.0.0.1", "[::1]"];

impl PublicUrl {
    /// The public address `text` names.
    ///
    /// # Errors
    /// The [`PublicUrlError`] of the first rule the text breaks.
    pub fn parse(text: &str) -> Result<Self, PublicUrlError> {
        let (secure, rest) = match text.strip_prefix("https://") {
            Some(rest) => (true, rest),
            None => (
                false,
                text.strip_prefix("http://").ok_or(PublicUrlError::Scheme)?,
            ),
        };
        if rest.contains(['?', '#']) {
            return Err(PublicUrlError::Path);
        }
        let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
        if !path.is_empty() {
            return Err(PublicUrlError::Path);
        }
        if authority.is_empty()
            || authority
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || c == '@')
        {
            return Err(PublicUrlError::Host);
        }
        let host = host_of(authority);
        if host.is_empty() {
            return Err(PublicUrlError::Host);
        }
        if !secure && !LOOPBACK_HOSTS.contains(&host) {
            return Err(PublicUrlError::NotLoopback);
        }
        Ok(Self(text.trim_end_matches('/').to_owned()))
    }

    /// The address as it is kept: no trailing slash.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The full address of a path below it, such as the inbox path of a notice's line.
    pub fn join(&self, path: &str) -> String {
        format!("{}{path}", self.0)
    }
}

/// The host of an authority, without its port: a bracketed IPv6 address up to its `]`, any other
/// up to its `:`.
fn host_of(authority: &str) -> &str {
    if authority.starts_with('[') {
        return authority
            .find(']')
            .and_then(|end| authority.get(..=end))
            .unwrap_or_default();
    }
    authority
        .split_once(':')
        .map_or(authority, |(host, _)| host)
}

impl fmt::Debug for PublicUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("PublicUrl").field(&self.0).finish()
    }
}

impl fmt::Display for PublicUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

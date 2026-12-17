//! Who is at the other end of a connection, as the system says it.

use std::os::unix::net::UnixStream;

use nix::unistd::Uid;

use yw_secret::model::ProcessId;

/// Whether the one who connected runs as `user`. One the system tells nothing of does not.
pub(super) fn is_of(stream: &UnixStream, user: Uid) -> bool {
    other_user(stream).is_ok_and(|other| other == user)
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn other_user(stream: &UnixStream) -> nix::Result<Uid> {
    nix::unistd::getpeereid(stream).map(|(user, _)| user)
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn other_user(stream: &UnixStream) -> nix::Result<Uid> {
    use nix::sys::socket::{getsockopt, sockopt::PeerCredentials};
    getsockopt(stream, PeerCredentials).map(|other| Uid::from_raw(other.uid()))
}

/// The process that used the other end last, or none when that end is closed. Its number can be that of
/// another process by now.
#[cfg(target_os = "macos")]
pub(super) fn process(stream: &UnixStream) -> Option<ProcessId> {
    use nix::sys::socket::{getsockopt, sockopt::LocalPeerPid};
    let number = getsockopt(stream, LocalPeerPid).ok()?;
    ProcessId::new(u32::try_from(number).ok()?)
}

/// None: elsewhere the system tells who connected and not who writes, and that can be another one.
#[cfg(not(target_os = "macos"))]
pub(super) fn process(_stream: &UnixStream) -> Option<ProcessId> {
    None
}

#[cfg(test)]
mod tests;

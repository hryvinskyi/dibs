//! `yw secret` as a spawned program. On macOS it talks to a host process in the test's own process: the
//! real one over real files, programs and the real socket, with a made-up vault and person; or to
//! something else that took the socket's place. Elsewhere there is no host process, and it says so.

#[cfg(test)]
#[cfg(target_os = "macos")]
mod door;
#[cfg(test)]
#[cfg(target_os = "macos")]
mod impostor;
#[cfg(test)]
#[cfg(target_os = "macos")]
mod journal;
#[cfg(test)]
#[cfg(target_os = "macos")]
mod machine;
#[cfg(test)]
#[cfg(target_os = "macos")]
mod rules;
#[cfg(test)]
#[cfg(target_os = "macos")]
mod runs;
#[cfg(test)]
#[cfg(target_os = "macos")]
mod setting;
#[cfg(test)]
#[cfg(target_os = "macos")]
mod support;

#[cfg(test)]
#[cfg(not(target_os = "macos"))]
mod elsewhere;

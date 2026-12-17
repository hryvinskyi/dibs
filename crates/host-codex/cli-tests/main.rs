//! The Codex integration run for real: the commands of its hook configuration fed hook input
//! against the in-process server, `yw mcp --host codex` called as Codex calls it, and `yw run`
//! starting Codex with no person at it.
//!
//! This is a test target of the `yw` command-line crate, which builds the binary it runs; its
//! source lives beside the adapter, so that only the adapter's directory names the host.

#[cfg(test)]
#[cfg(unix)]
mod runs;
#[cfg(test)]
mod sessions;
#[cfg(test)]
mod support;

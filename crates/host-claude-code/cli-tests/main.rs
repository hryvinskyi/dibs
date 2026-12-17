//! The Claude Code integration run for real: `yw hook claude-code <event>` fed synthetic hook
//! input against the in-process server, `yw mcp --host claude-code` pushing to a session as its
//! channel, the plugin's `yw-hook` wrapper over fake and real `yw` binaries, `yw secret run` in a
//! session's shell, and `yw run` starting Claude Code with no person at it.
//!
//! This is a test target of the `yw` command-line crate, which builds the binary it runs; its
//! source lives beside the adapter, so that only the adapter's directory names the host.

#[cfg(test)]
mod between;
#[cfg(test)]
mod channel;
#[cfg(test)]
mod hooks;
#[cfg(test)]
#[cfg(unix)]
mod runs;
#[cfg(test)]
#[cfg(target_os = "macos")]
mod secret;
#[cfg(test)]
mod support;
#[cfg(test)]
mod wrapper;

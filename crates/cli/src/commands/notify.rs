//! `dibs notify`: where dibs tells the caller, in Slack, Telegram or email, that something waits
//! for them none of their sessions showed. The caller lists their channels, sets one, confirms it
//! with the code that reached it, and removes it.

use serde::Serialize;

use dibs_client::api::{ConfirmChannel, NotifyChannel, SetChannel, SetChannelAnswer};
use dibs_domain::notify::ChannelKind;

use crate::cli::{NotifyArgs, NotifyCommand};
use crate::context::Context;
use crate::failure::Failure;

/// What removing a channel left: nothing set for the kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChannelRemoved {
    /// The kind that was removed.
    pub kind: ChannelKind,
    /// Always `none`.
    pub state: &'static str,
}

/// Runs `dibs notify`.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn run(args: NotifyArgs, ctx: &Context) -> Result<(), Failure> {
    match args.command {
        None => list(ctx).await,
        Some(NotifyCommand::Slack(args)) => set(ChannelKind::Slack, Some(args.member), ctx).await,
        Some(NotifyCommand::Telegram) => set(ChannelKind::Telegram, None, ctx).await,
        Some(NotifyCommand::Email(args)) => set(ChannelKind::Email, Some(args.address), ctx).await,
        Some(NotifyCommand::Confirm(args)) => confirm(args.code, ctx).await,
        Some(NotifyCommand::Off(args)) => off(args.kind, ctx).await,
    }
}

/// Lists each kind of channel the server offers or the caller has, and where the caller's own
/// stands.
async fn list(ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let channels = connection
        .client
        .notify_channels()
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&channels, || {
        if channels.channels.is_empty() {
            return "This server offers no channel to tell you through.".to_owned();
        }
        channels
            .channels
            .iter()
            .map(channel_line)
            .collect::<Vec<_>>()
            .join("\n")
    });
    Ok(())
}

/// Sets the channel of a kind and says what to do with the code.
async fn set(kind: ChannelKind, address: Option<String>, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let handed = connection
        .client
        .set_channel(
            kind,
            &SetChannel {
                address: address.clone(),
            },
        )
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer
        .show(&handed, || set_text(address.as_deref(), &handed));
    Ok(())
}

/// Confirms the pending channel the code belongs to.
async fn confirm(code: String, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let confirmed = connection
        .client
        .confirm_channel(&ConfirmChannel { code })
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&confirmed, || {
        format!("Your {} channel is confirmed.", confirmed.kind)
    });
    Ok(())
}

/// Removes the channel of a kind.
async fn off(kind: ChannelKind, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    connection
        .client
        .remove_channel(kind)
        .await
        .map_err(|error| connection.failed(error))?;
    let removed = ChannelRemoved {
        kind,
        state: "none",
    };
    ctx.printer
        .show(&removed, || format!("Your {kind} channel is removed."));
    Ok(())
}

/// One line for a kind of channel: `email: confirmed (alice@example.com)`.
pub fn channel_line(channel: &NotifyChannel) -> String {
    let address = channel
        .address
        .as_deref()
        .map(|address| format!(" ({address})"))
        .unwrap_or_default();
    let kind = &channel.kind;
    let state = match channel.state.as_str() {
        "none" => return format!("{kind}: not set"),
        "pending" => format!("waiting for its code{address}"),
        "confirmed" => format!("confirmed{address}"),
        "broken" => format!("broken{address}; set it again to use it"),
        other => format!("{other}{address}"),
    };
    if channel.offered {
        format!("{kind}: {state}")
    } else {
        format!("{kind}: {state}; not offered by this server now")
    }
}

/// What to do next once a channel is set: confirm the code that went to `address`, or, for a
/// Telegram chat, send the code to the bot.
pub fn set_text(address: Option<&str>, answer: &SetChannelAnswer) -> String {
    match (&answer.code, &answer.bot) {
        (Some(code), Some(bot)) => {
            format!("Send `/start {code}` to @{bot} in Telegram within 15 minutes.")
        }
        _ => format!(
            "A code was sent to {}. Run `dibs notify confirm <code>` within 15 minutes.",
            address.unwrap_or("the channel")
        ),
    }
}

#[cfg(test)]
mod tests;

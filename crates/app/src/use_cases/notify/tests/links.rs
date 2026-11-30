//! Linking a Telegram chat by the code a member sends the bot.

use time::Duration;

use dibs_domain::notify::{ChannelKind, link_refused_text};

use super::*;
use crate::ports::LinkUpdate;
use crate::use_cases::{ChannelSet, TakeChannelLinks};

fn update(chat: &str, private: bool, text: &str) -> LinkUpdate {
    LinkUpdate {
        chat: ChannelAddress::parse(ChannelKind::Telegram, chat).unwrap(),
        private,
        text: text.to_owned(),
    }
}

async fn link_code(world: &World, who: &Actor) -> String {
    let set = world
        .channels()
        .set(who, ChannelKind::Telegram, None)
        .await
        .unwrap();
    let ChannelSet::LinkCode { code, bot_name, .. } = set else {
        panic!("a link code: {set:?}");
    };
    assert_eq!(bot_name, "dibs_example_bot");
    code.expose().to_owned()
}

/// The replies the bot sent, each with the chat it went to.
fn replies(world: &World) -> Vec<(String, String)> {
    world
        .telegram
        .taken()
        .into_iter()
        .filter_map(|call| match call.what {
            Outgoing::Plain(text) => Some((call.to.as_str().to_owned(), text)),
            Outgoing::Notice { .. } => None,
        })
        .collect()
}

#[tokio::test]
async fn only_a_valid_code_from_a_private_chat_links_it_and_every_other_start_is_refused() {
    let world = World::new().await;
    let take = TakeChannelLinks::new(&world.deps);
    take.execute().await.unwrap();
    assert_eq!(
        world.inbox.reads(),
        0,
        "nothing is read while no link waits"
    );

    let bobs = link_code(&world, &world.env.bob.actor).await;
    world.advance(Duration::minutes(10));
    let alices = link_code(&world, &world.env.alice.actor).await;
    world.advance(Duration::minutes(5));
    world.inbox.deliver(Ok(vec![
        update("5151", true, &format!("/start {bobs}")),
        update("4242", true, "/start"),
        update("-100777", false, &format!("/start {alices}")),
        update("4242", true, "hello"),
    ]));
    take.execute().await.unwrap();
    let refused = link_refused_text();
    assert_eq!(
        replies(&world),
        [
            ("5151".to_owned(), refused.clone()),
            ("4242".to_owned(), refused.clone()),
            ("-100777".to_owned(), refused),
        ],
        "an expired code, a start with no code and a group chat are refused; other text is not answered"
    );
    assert!(
        world
            .channel(world.env.bob.actor.member, ChannelKind::Telegram)
            .await
            .is_some_and(|channel| matches!(channel.state, ChannelState::Pending { .. })),
        "an expired code links nothing"
    );

    world
        .inbox
        .deliver(Ok(vec![update("4242", true, &format!("/start {alices}"))]));
    take.execute().await.unwrap();
    let channel = world
        .channel(world.env.alice.actor.member, ChannelKind::Telegram)
        .await
        .unwrap();
    assert!(
        matches!(&channel.state, ChannelState::Confirmed { address, .. } if address.as_str() == "4242"),
        "the group left her code pending, and her own chat linked: {channel:?}"
    );
    let last = replies(&world).pop().unwrap();
    assert_eq!(last.0, "4242");
    assert!(
        last.1.contains("alice") && last.1.contains("widgets"),
        "{}",
        last.1
    );
}

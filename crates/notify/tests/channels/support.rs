//! What the tests of every channel share: a notice, the public address and a time limit.

use std::future::Future;
use std::time::Duration;

use yw_app::ports::Outgoing;
use yw_app::public_url::PublicUrl;
use yw_domain::notify::{NoticeText, NoticeTextLine};

/// The public address the notices link below.
pub const BASE: &str = "https://yw.example.com";

/// The path of the one line of [`notice`].
pub const PATH: &str = "/ui/inbox/thr_1#m-msg_1";

/// A notice of one line about a conversation with `subject`.
pub fn notice(subject: &str) -> Outgoing {
    notice_of(1, subject)
}

/// A notice of `count` lines, each about a conversation with `subject`, numbered by its path.
pub fn notice_of(count: usize, subject: &str) -> Outgoing {
    let lines = (0..count)
        .map(|n| NoticeTextLine {
            headline: "An urgent message from bob".to_owned(),
            subject: subject.to_owned(),
            path: if n == 0 {
                PATH.to_owned()
            } else {
                format!("/ui/inbox/thr_{n}#m-msg_{n}")
            },
        })
        .collect();
    Outgoing::Notice {
        text: NoticeText {
            title: "yw - acme: An urgent message from bob".to_owned(),
            lines,
            more: 0,
        },
        base: PublicUrl::parse(BASE).expect("a public address"),
    }
}

/// What `work` answers, which must come before the 10 seconds a request to the server may take.
pub async fn within_request_limit<T>(work: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(10), work)
        .await
        .expect("an answer within 10 seconds")
}

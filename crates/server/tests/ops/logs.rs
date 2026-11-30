//! The server's log: what the HTTP, TLS and mail clients write below a warning never reaches it,
//! whatever level dibs logs at, so no request address with a bot's token in it is written.

use std::io::{self, Write};
use std::sync::{Arc, Mutex, PoisonError};

use tracing::level_filters::LevelFilter;
use tracing_subscriber::util::SubscriberInitExt;

use dibs_app::ports::{ChannelSender, Outgoing};
use dibs_domain::notify::{ChannelAddress, ChannelKind};
use dibs_fake_endpoints::{FakeHttp, HttpAnswer};
use dibs_notify::{Secret, TelegramBot};
use dibs_server::commands::logger;

const TOKEN: &str = "123456789:AAmadeUpTokenForTestsOnly_abcd";

/// Everything the log wrote, shared with the writer the log is given.
#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Captured {
    fn text(&self) -> String {
        let bytes = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

impl Write for Captured {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn a_debug_log_keeps_dibs_lines_and_drops_what_the_clients_log_below_a_warning() {
    let captured = Captured::default();
    let writer = captured.clone();
    let _log = logger(LevelFilter::DEBUG, move || writer.clone()).set_default();
    let telegram = FakeHttp::start(HttpAnswer::new(200, r#"{"ok":true,"result":{}}"#)).unwrap();
    let bot = TelegramBot::new(
        &telegram.url(),
        Secret::new(TOKEN),
        "acme_dibs_bot".to_owned(),
    )
    .unwrap();
    let chat = ChannelAddress::parse(ChannelKind::Telegram, "4242").unwrap();

    let sent = bot
        .sender()
        .send(&chat, &Outgoing::Plain("linked".to_owned()))
        .await;
    tracing::debug!(target: "dibs_server::notifier", "a line of dibs's own");
    tracing::warn!(target: "reqwest::connect", "a warning of the HTTP client");
    tracing::debug!(target: "reqwest::connect", "POST /bot{TOKEN}/sendMessage");
    tracing::debug!(target: "hyper::proto", "POST /bot{TOKEN}/sendMessage");
    tracing::debug!(target: "hyper_util::client", "POST /bot{TOKEN}/sendMessage");
    tracing::debug!(target: "h2::codec", "POST /bot{TOKEN}/sendMessage");
    tracing::debug!(target: "rustls::client", "POST /bot{TOKEN}/sendMessage");
    tracing::debug!(target: "lettre::transport", "AUTH PLAIN {TOKEN}");

    assert_eq!(sent, Ok(()));
    assert_eq!(telegram.requests().len(), 1);
    let text = captured.text();
    assert!(text.contains("a line of dibs's own"), "{text}");
    assert!(text.contains("a warning of the HTTP client"), "{text}");
    assert!(!text.contains(TOKEN), "{text}");
}

//! The window a secret's value is typed in.

mod typed;

use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSAlert, NSSecureTextField};
use yw_secret::model::{Declined, SecretValue};
use yw_secret::ports::{SecretAsk, SecretEntry, Withdrawal};
use zeroize::Zeroizing;

use crate::MainThread;
use crate::widgets::{self, string};

const WIDTH: f64 = 340.0;
const FIELD_HEIGHT: f64 = 24.0;
/// The height of one field with the space under it.
const ROW: f64 = 32.0;

/// Takes a value in two fields that show dots. The fields are emptied when the window closes, and the
/// copies this crate makes are wiped.
///
/// AppKit keeps copies of its own of what is typed, in the fields, their editor and its strings. This
/// process cannot reach them to wipe them, so a value typed here stays in its memory for an unknown
/// time.
#[derive(Debug, Clone)]
pub struct ValueWindow {
    main: MainThread,
}

impl ValueWindow {
    /// The window, opened on `main`. Asking from the main thread itself is refused.
    pub const fn new(main: MainThread) -> Self {
        Self { main }
    }
}

impl SecretEntry for ValueWindow {
    fn enter(
        &self,
        ask: &SecretAsk<'_>,
        limit: Duration,
        withdrawal: &Withdrawal,
    ) -> Result<SecretValue, Declined> {
        let asked = Instant::now();
        let question = format!("Type the value of \u{201c}{}\u{201d}", ask.name);
        let explanation = typed::explanation(ask);
        let mut note = explanation.clone();
        loop {
            let question = question.clone();
            let left = limit.saturating_sub(asked.elapsed());
            let answer = self
                .main
                .ask(left, withdrawal, move |main| show(main, &question, &note))??;
            match answer {
                Ok(value) => return Ok(value),
                Err(why) => note = format!("{why}\n\n{explanation}"),
            }
        }
    }
}

/// What was typed, or why it is not taken.
fn show(
    main: MainThreadMarker,
    question: &str,
    note: &str,
) -> Result<Result<SecretValue, String>, Declined> {
    const STORE: usize = 0;

    let alert = NSAlert::new(main);
    alert.setMessageText(&string(question));
    alert.setInformativeText(&string(note));
    alert.addButtonWithTitle(&string("Store"));
    alert
        .addButtonWithTitle(&string("Cancel"))
        .setKeyEquivalent(&string("\u{1b}"));
    let first = field(main, "The value", ROW);
    let second = field(main, "The value again", 0.0);
    let panel = widgets::panel(
        main,
        widgets::rectangle(0.0, WIDTH, 2.0 * ROW),
        &[&first, &second],
    );
    alert.setAccessoryView(Some(&panel));
    alert.layout();
    widgets::show_lock(&alert);

    let button = widgets::run(&alert, &first);
    let one = Zeroizing::new(first.stringValue().to_string());
    let other = Zeroizing::new(second.stringValue().to_string());
    for field in [&first, &second] {
        field.setStringValue(&string(""));
    }
    match button {
        Some(STORE) => Ok(typed::typed(&one, &other)),
        Some(_) => Err(Declined::Refused),
        None => Err(Declined::Unavailable),
    }
}

fn field(main: MainThreadMarker, hint: &str, y: f64) -> Retained<NSSecureTextField> {
    let field = NSSecureTextField::initWithFrame(
        NSSecureTextField::alloc(main),
        widgets::rectangle(y, WIDTH, FIELD_HEIGHT),
    );
    field.setPlaceholderString(Some(&string(hint)));
    field
}

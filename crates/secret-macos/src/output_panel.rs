//! The window that shows private output.

mod text;

use std::cell::RefCell;
use std::time::Duration;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSViewController, NSWindow};
use yw_secret::model::{ProgramOutput, RunId};
use yw_secret::ports::{OutputWindow, WindowUnavailable, Withdrawal};

use crate::MainThread;
use crate::widgets::{self, string};

const WIDTH: f64 = 760.0;
const HEIGHT: f64 = 480.0;

thread_local! {
    /// The windows that are open. One goes from here, with its text, when a later one opens after it
    /// was closed.
    static OPEN: RefCell<Vec<Retained<NSWindow>>> = const { RefCell::new(Vec::new()) };
}

/// Shows the output in a window of its own, which the person closes. Its text can be selected, and
/// copied by a right-click.
#[derive(Debug, Clone)]
pub struct OutputPanel {
    main: MainThread,
}

impl OutputPanel {
    /// The window, opened on `main`. Showing from the main thread itself is refused.
    pub const fn new(main: MainThread) -> Self {
        Self { main }
    }
}

impl OutputWindow for OutputPanel {
    /// Waits for a question that is open to be answered, then opens the window.
    fn show(&self, run: RunId, output: &ProgramOutput) -> Result<(), WindowUnavailable> {
        let title = format!("yw: the output of run {run}");
        let text = text::panel_text(output);
        self.main
            .ask(Duration::MAX, &Withdrawal::default(), move |main| {
                open(main, &title, &text)
            })
            .ok()
            .flatten()
            .ok_or(WindowUnavailable)
    }
}

fn open(main: MainThreadMarker, title: &str, text: &str) -> Option<()> {
    let text = widgets::scrolling_text(main, text, widgets::rectangle(0.0, WIDTH, HEIGHT))?;
    let controller = NSViewController::new(main);
    controller.setView(&text);
    let window = NSWindow::windowWithContentViewController(&controller);
    window.setTitle(&string(title));
    window.center();
    window.makeKeyAndOrderFront(None);
    widgets::bring_to_front(&window);
    OPEN.with_borrow_mut(|open| {
        open.retain(|window| window.isVisible() || window.isMiniaturized());
        open.push(window);
    });
    Some(())
}

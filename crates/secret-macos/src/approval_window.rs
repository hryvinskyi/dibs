//! The window that puts a run to the person.

mod heights;
mod panel;
mod view;

use std::rc::Rc;
use std::time::Duration;

use objc2::MainThreadMarker;
use objc2_app_kit::NSScreen;
use yw_secret::model::{Approval, Declined};
use yw_secret::ports::{ApprovalAsk, Approver, Withdrawal};

pub use self::panel::ApprovalPanel;
pub use self::view::ApprovalView;
use crate::MainThread;
use crate::main_thread::watch;

/// Asks in a window before every other one. What decides is open in it: the secrets, the whole command
/// and the asker's reason. The texts of the files, what was checked and the settings are one click
/// away, each under a line that names it. It starts at the strictest choices, and takes the Return and
/// the Escape key for a refusal.
#[derive(Debug, Clone)]
pub struct ApprovalWindow {
    main: MainThread,
}

impl ApprovalWindow {
    /// The window, opened on `main`. Asking from the main thread itself is refused.
    pub const fn new(main: MainThread) -> Self {
        Self { main }
    }
}

impl Approver for ApprovalWindow {
    fn approve(
        &self,
        ask: &ApprovalAsk<'_>,
        limit: Duration,
        withdrawal: &Withdrawal,
    ) -> Result<Approval, Declined> {
        let view = ApprovalView::of(ask);
        self.main
            .ask(limit, withdrawal, move |main| show(main, view))?
    }
}

fn show(main: MainThreadMarker, view: ApprovalView) -> Result<Approval, Declined> {
    let height = NSScreen::mainScreen(main).map_or(0.0, |screen| screen.visibleFrame().size.height);
    let panel = Rc::new(ApprovalPanel::new(main, view, height).ok_or(Declined::Unavailable)?);
    watch(main, &panel, ApprovalPanel::look);
    panel.run()
}

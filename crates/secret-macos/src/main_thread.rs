//! The main thread, which AppKit needs, and how work gets to it from the others.

mod turn;

use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::time::Duration;

use dispatch2::{DispatchQueue, DispatchTime, MainThreadBound};
use objc2::MainThreadMarker;
use objc2::rc::autoreleasepool;
use objc2_app_kit::{
    NSAlertFirstButtonReturn, NSApplication, NSApplicationActivationPolicy, NSEvent, NSEventMask,
    NSEventModifierFlags, NSEventType, NSPopUpButton, NSView,
};
use objc2_foundation::{NSDate, NSPoint, NSString};
use yw_secret::model::Declined;
use yw_secret::ports::Withdrawal;

use self::turn::Turn;

/// What `runModal` returns for a window that was closed from outside. No button has it.
const CLOSED: isize = -1;

/// How long [`watch`] waits between two looks: too short for a person to notice.
const BETWEEN_LOOKS: Duration = Duration::from_millis(40);

enum Order {
    Work(Box<dyn FnOnce(MainThreadMarker) + Send>),
    Stop,
}

/// The app's loop, for the main thread to run. It is not `Send`.
pub struct MainLoop {
    orders: Receiver<Order>,
    main: MainThreadMarker,
}

/// Carries work to the main thread. The windows take one; its clones reach the same loop.
#[derive(Debug, Clone)]
pub struct MainThread {
    orders: Sender<Order>,
}

impl std::fmt::Debug for Order {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Work(_) => "Work",
            Self::Stop => "Stop",
        })
    }
}

impl MainLoop {
    /// The loop and the handle to it, or none when this is not the main thread.
    pub fn claim() -> Option<(Self, MainThread)> {
        let main = MainThreadMarker::new()?;
        let (orders, received) = mpsc::channel();
        Some((
            Self {
                orders: received,
                main,
            },
            MainThread { orders },
        ))
    }

    /// Runs the app, without a place in the Dock, until [`MainThread::stop`]. Whatever else the
    /// process does runs in other threads.
    pub fn run(self) {
        let app = NSApplication::sharedApplication(self.main);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        app.finishLaunching();
        let mode = NSString::from_str("kCFRunLoopDefaultMode");
        while autoreleasepool(|_| {
            loop {
                match self.orders.try_recv() {
                    Ok(Order::Work(work)) => work(self.main),
                    Ok(Order::Stop) | Err(TryRecvError::Disconnected) => return false,
                    Err(TryRecvError::Empty) => break,
                }
            }
            let event = app.nextEventMatchingMask_untilDate_inMode_dequeue(
                NSEventMask::Any,
                Some(&NSDate::distantFuture()),
                &mode,
                true,
            );
            if let Some(event) = event {
                app.sendEvent(&event);
            }
            true
        }) {}
    }
}

impl MainThread {
    /// Ends the loop, after the window that is open, if any.
    pub fn stop(&self) {
        self.order(Order::Stop);
    }

    /// Has the main thread run `window`, which shows one modal window and returns its answer, and
    /// waits for it. Windows open one after the other.
    ///
    /// # Errors
    /// [`Declined::TimedOut`] or [`Declined::Withdrawn`] when that came first: the window is closed
    /// then, or never opened. [`Declined::Unavailable`] when the loop has ended, or when this is the
    /// main thread itself, which cannot wait for itself.
    pub(crate) fn ask<R: Send + 'static>(
        &self,
        limit: Duration,
        withdrawal: &Withdrawal,
        window: impl FnOnce(MainThreadMarker) -> R + Send + 'static,
    ) -> Result<R, Declined> {
        if MainThreadMarker::new().is_some() {
            return Err(Declined::Unavailable);
        }
        let (give, answer) = mpsc::channel();
        let turn = Arc::new(Turn::new());
        let here = Arc::clone(&turn);
        self.order(Order::Work(Box::new(move |main| {
            if here.begin() {
                let given = window(main);
                here.end();
                // The one who waits may be gone. Nobody needs the answer then.
                let _ = give.send(given);
            }
        })));
        turn::wait(&answer, &turn, || close_window_of(&turn), limit, withdrawal)
    }

    fn order(&self, order: Order) {
        // A loop that has ended takes no orders. Whoever waits sees that no answer can come.
        if self.orders.send(order).is_ok() {
            on_main_queue(wake);
        }
    }
}

/// Runs `work` on the main thread at its next chance, inside a modal window too.
pub(crate) fn on_main_queue(work: impl FnOnce(MainThreadMarker) + Send + 'static) {
    DispatchQueue::main().exec_async(move || {
        if let Some(main) = MainThreadMarker::new() {
            work(main);
        }
    });
}

/// Calls `look` with `watched` on the main thread again and again, inside a modal window too, for as long
/// as somebody else holds `watched`.
///
/// A control tells of a click through a method of an object, and to name one takes `unsafe`. So a
/// window that changes with its controls looks at them instead.
pub(crate) fn watch<T: 'static>(
    main: MainThreadMarker,
    watched: &Rc<T>,
    look: fn(&T, MainThreadMarker),
) {
    look_later(MainThreadBound::new(Rc::downgrade(watched), main), look);
}

fn look_later<T: 'static>(watched: MainThreadBound<Weak<T>>, look: fn(&T, MainThreadMarker)) {
    let look_now = move || {
        if let Some(main) = MainThreadMarker::new()
            && let Some(there) = watched.get(main).upgrade()
        {
            look(&there, main);
            look_later(watched, look);
        }
    };
    if let Ok(then) = DispatchTime::try_from(BETWEEN_LOOKS) {
        // The queue takes everything.
        let _ = DispatchQueue::main().after(then, look_now);
    }
}

/// Ends the modal window that is open, as if the button at the place `button` was pressed.
pub(crate) fn press(main: MainThreadMarker, button: usize) {
    end_modal(
        main,
        NSAlertFirstButtonReturn.saturating_add_unsigned(button),
    );
}

fn end_modal(main: MainThreadMarker, code: isize) {
    NSApplication::sharedApplication(main).stopModalWithCode(code);
    wake(main);
}

/// Has the window of `turn` closed, unless it is gone by the time the main thread gets to this. One whose
/// pop-up menu is open closes at a later call, when the menu is gone.
fn close_window_of(turn: &Arc<Turn>) {
    let turn = Arc::clone(turn);
    on_main_queue(move |main| {
        let app = NSApplication::sharedApplication(main);
        if let Some(window) = app.modalWindow().filter(|_| turn.is_open()) {
            if let Some(content) = window.contentView() {
                close_menus(&content);
            }
            end_modal(main, CLOSED);
        }
    });
}

fn close_menus(view: &NSView) {
    for inner in view.subviews() {
        close_menus(&inner);
        if let Some(menu) = inner
            .downcast::<NSPopUpButton>()
            .ok()
            .and_then(|it| it.menu())
        {
            menu.cancelTracking();
        }
    }
}

/// Gives the app an event: only after one does its loop look for orders, and a modal window for its end.
fn wake(main: MainThreadMarker) {
    let event = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
        NSEventType::ApplicationDefined,
        NSPoint::ZERO,
        NSEventModifierFlags::empty(),
        0.0,
        0,
        None,
        0,
        0,
        0,
    );
    if let Some(event) = event {
        NSApplication::sharedApplication(main).postEvent_atStart(&event, false);
    }
}

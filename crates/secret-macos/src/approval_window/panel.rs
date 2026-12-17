//! The controls of the approval window, where each of them is, and what they say at the end.
//!
//! The controls change their own state at a click. [`ApprovalPanel::look`] sees that, and folds, opens and
//! words the window anew.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAlert, NSBox, NSButton, NSButtonType, NSControlStateValueOff, NSFont, NSPopUpButton,
    NSScreen, NSScrollView, NSTextField, NSView, NSWindow,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use yw_secret::model::{Approval, Declined};

use super::heights::{Part, share};
use super::view::{ApprovalView, BUTTONS, Choice, Picked, REFUSE};
use crate::drawn::in_order;
use crate::main_thread::press;
use crate::widgets::{self, Face, TextBox, string};

const WIDTH: f64 = 652.0;
/// Where the texts beside the labels start.
const TEXTS: f64 = 108.0;
/// The space around what lies on a card, and around the line between two rows.
const AROUND: f64 = 12.0;
const BETWEEN: f64 = 9.0;
/// How far what was folded is set in from its line.
const INDENT: f64 = 30.0;
const GAP: f64 = 10.0;
/// The height of a label beside a text.
const LABEL: f64 = 15.0;
/// The height of a line that folds, and of a label.
const LINE: f64 = 22.0;
/// The height of a control, and how far the next one is below its top.
const CONTROL: f64 = 24.0;
const CONTROL_STEP: f64 = 28.0;
/// The size of the window's own words, and of a remark.
const WORDS: f64 = 12.0;
const REMARK: f64 = 10.0;

/// How many lines of each row are seen at once. The half line shows that there is more.
const ROW_LINES: [f64; 3] = [3.5, 5.5, 3.5];
const LEAST_ROW_LINES: f64 = 1.5;
/// How many of the lines that fold are seen at once, and the highest a text is that one of them opens.
const FOLDING_LINES: f64 = 5.5;
const OPENED: f64 = 13.5 * Face::Code.line() + 2.0 * BETWEEN;

/// The approval window, put together and not shown yet.
#[derive(Debug)]
pub struct ApprovalPanel {
    view: ApprovalView,
    alert: Retained<NSAlert>,
    refuse: Retained<NSButton>,
    /// Takes the Escape key, which no button that has the Return key can take too. It cannot be seen.
    escape: Retained<NSButton>,
    board: Retained<NSView>,
    card: Retained<NSBox>,
    dividers: Vec<Retained<NSBox>>,
    rows: Vec<RowControls>,
    folds: Retained<NSScrollView>,
    folded: Vec<FoldedControls>,
    settings: Retained<NSButton>,
    fixed: Retained<NSPopUpButton>,
    output: Retained<NSPopUpButton>,
    delivery: Retained<NSPopUpButton>,
    scope: Retained<NSPopUpButton>,
    /// How high the board may be, so that the whole window is on the screen.
    room: f64,
    /// What the window was last arranged and worded for.
    shown: RefCell<State>,
}

#[derive(Debug)]
struct RowControls {
    label: Retained<NSTextField>,
    /// Says that the text goes on.
    more: Retained<NSTextField>,
    text: TextBox,
}

#[derive(Debug)]
struct FoldedControls {
    line: Retained<NSButton>,
    card: Retained<NSBox>,
    text: TextBox,
}

impl FoldedControls {
    /// How high the card is with all of its text, or with as much of it as is seen at once.
    fn height(&self) -> f64 {
        (self.text.whole + 2.0 * BETWEEN).min(OPENED)
    }
}

/// What the person has clicked so far.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct State {
    picked: Picked,
    /// Which of the folded parts are open.
    open: Vec<bool>,
    settings: bool,
}

impl ApprovalPanel {
    /// The window for `view` on a screen that has `height` for windows. None when the system gives no
    /// button.
    pub fn new(main: MainThreadMarker, view: ApprovalView, height: f64) -> Option<Self> {
        let alert = NSAlert::new(main);
        alert.setMessageText(&string(&in_order(&view.question)));
        for title in BUTTONS {
            alert
                .addButtonWithTitle(&string(title))
                .setKeyEquivalent(&string(""));
        }
        let refuse = alert.buttons().iter().nth(REFUSE)?;
        refuse.setKeyEquivalent(&string("\r"));

        let start = Picked::default();
        let panel = Self {
            refuse,
            escape: escape(main),
            board: NSView::initWithFrame(NSView::alloc(main), widgets::rectangle(0.0, WIDTH, LINE)),
            card: widgets::card(main),
            dividers: view
                .rows
                .iter()
                .skip(1)
                .map(|_| widgets::divider(main))
                .collect(),
            rows: view
                .rows
                .iter()
                .map(|row| RowControls {
                    label: widgets::label(main, row.label, WORDS),
                    more: widgets::label(main, "scroll to read all", REMARK),
                    text: TextBox::new(main, &row.text, row.face, WIDTH - TEXTS - AROUND),
                })
                .collect(),
            folds: NSScrollView::new(main),
            folded: view
                .folded
                .iter()
                .map(|part| FoldedControls {
                    line: widgets::folding_line(main, &part.line, WORDS),
                    card: widgets::card(main),
                    text: TextBox::new(
                        main,
                        &part.text,
                        Face::Code,
                        WIDTH - INDENT - widgets::bar_width(main) - 2.0 * BETWEEN,
                    ),
                })
                .collect(),
            settings: widgets::folding_line(main, &view.settings(start), WORDS),
            fixed: control(main, words(&view.fixed)),
            output: control(main, words(&view.output)),
            delivery: control(main, words(&view.delivery)),
            scope: control(main, view.reaches(start)),
            room: 0.0,
            shown: RefCell::default(),
            view,
            alert,
        };
        Some(panel.assembled(main, height))
    }

    fn assembled(mut self, main: MainThreadMarker, height: f64) -> Self {
        let document = NSView::new(main);
        for part in &self.folded {
            document.addSubview(&part.line);
            document.addSubview(&part.card);
            document.addSubview(&part.text.scroll);
        }
        self.folds.setDrawsBackground(false);
        self.folds.setDocumentView(Some(&document));
        self.board.addSubview(&self.card);
        for divider in &self.dividers {
            self.board.addSubview(divider);
        }
        for row in &self.rows {
            self.board.addSubview(&row.label);
            self.board.addSubview(&row.more);
            self.board.addSubview(&row.text.scroll);
        }
        let controls: [&NSView; 7] = [
            &self.folds,
            &self.settings,
            &self.fixed,
            &self.output,
            &self.delivery,
            &self.scope,
            &self.escape,
        ];
        for control in controls {
            self.board.addSubview(control);
        }
        self.alert.setAccessoryView(Some(&self.board));
        widgets::show_lock(&self.alert);
        self.alert.layout();
        let others = self.window().frame().size.height - self.board.frame().size.height;
        self.room = height - others;
        let state = self.state();
        self.arrange(&state);
        self.shown.replace(state);
        self
    }

    /// Shows the window and returns the answer.
    ///
    /// # Errors
    /// [`Declined`] for everything but a choice to allow.
    pub(super) fn run(&self) -> Result<Approval, Declined> {
        let button = widgets::run(&self.alert, &self.refuse).ok_or(Declined::Unavailable)?;
        self.answer(button)
    }

    /// The window itself.
    pub fn window(&self) -> Retained<NSWindow> {
        self.alert.window()
    }

    /// Has the window follow what the person clicked, and presses the button that refuses when they
    /// pressed Escape.
    pub fn look(&self, main: MainThreadMarker) {
        if self.is_escaped() {
            press(main, REFUSE);
        }
        let state = self.state();
        if *self.shown.borrow() == state {
            return;
        }
        widgets::say(&self.settings, &self.view.settings(state.picked));
        for (place, words) in (0..).zip(self.view.reaches(state.picked)) {
            if let Some(item) = self.scope.itemAtIndex(place) {
                item.setTitle(&string(&in_order(&words)));
            }
        }
        self.scope.synchronizeTitleAndSelectedItem();
        self.arrange(&state);
        self.shown.replace(state);
    }

    /// What the button at the place `button` means, with the controls as they are now. Choices that
    /// the window had no time to put into words were not seen, so they allow nothing.
    ///
    /// # Errors
    /// [`Declined`] for everything but a choice to allow.
    pub fn answer(&self, button: usize) -> Result<Approval, Declined> {
        let picked = self.picked();
        let approval = self.view.approval(button, picked)?;
        if self.shown.borrow().picked == picked {
            Ok(approval)
        } else {
            Err(Declined::Unavailable)
        }
    }

    /// Whether the person pressed Escape.
    pub fn is_escaped(&self) -> bool {
        is_on(&self.escape)
    }

    fn state(&self) -> State {
        State {
            picked: self.picked(),
            open: self.folded.iter().map(|part| is_on(&part.line)).collect(),
            settings: is_on(&self.settings),
        }
    }

    fn picked(&self) -> Picked {
        // A control where nothing is picked has the place -1. No choice is at the place it becomes.
        let place = |control: &NSPopUpButton| {
            usize::try_from(control.indexOfSelectedItem()).unwrap_or(usize::MAX)
        };
        Picked {
            fixed: place(&self.fixed),
            output: place(&self.output),
            delivery: place(&self.delivery),
            scope: place(&self.scope),
        }
    }

    /// Puts every control where it belongs in `state`, and gives the window the height that takes. Its
    /// upper edge stays where it is.
    fn arrange(&self, state: &State) {
        let settings = if state.settings {
            3.0 * CONTROL_STEP
        } else {
            0.0
        };
        let on_card = 2.0 * AROUND + self.dividers.len() as f64 * (2.0 * BETWEEN + 1.0);
        let others = on_card + GAP + LINE + settings + 2.0 * GAP + CONTROL;
        let opened = if state.open.contains(&true) {
            OPENED + GAP
        } else {
            0.0
        };
        let folds = self.arrange_folds(state);
        let mut parts: Vec<Part> = self
            .rows
            .iter()
            .zip(ROW_LINES)
            .map(|(row, lines)| Part {
                wanted: row.text.whole.min(lines * row.text.face.line()),
                least: LEAST_ROW_LINES * row.text.face.line(),
            })
            .collect();
        parts.push(Part {
            wanted: folds.min(FOLDING_LINES * LINE + opened),
            least: LINE,
        });
        let heights = share(self.room - others, &parts);

        let whole = heights.iter().sum::<f64>() + others;
        let mut column = Column { left: whole };
        self.board.setFrameSize(NSSize::new(WIDTH, whole));
        column.take(AROUND);
        for (place, (row, height)) in self.rows.iter().zip(&heights).enumerate() {
            if let Some(divider) = place.checked_sub(1).and_then(|it| self.dividers.get(it)) {
                let y = column.take(BETWEEN + 1.0);
                divider.setFrame(at(AROUND, y, WIDTH - 2.0 * AROUND, 1.0));
                column.take(BETWEEN);
            }
            let y = column.take(*height);
            let (top, beside) = (y + height, TEXTS - AROUND);
            row.text
                .place(at(TEXTS, y, WIDTH - TEXTS - AROUND, *height));
            row.label.setFrame(at(AROUND, top - LABEL, beside, LABEL));
            row.more
                .setFrame(at(AROUND, top - 2.0 * LABEL, beside, LABEL));
            row.more.setHidden(*height >= row.text.whole);
        }
        let y = column.take(AROUND);
        self.card.setFrame(at(0.0, y, WIDTH, whole - y));
        column.take(GAP);
        let height = heights.last().copied().unwrap_or_default();
        self.place_folds(state, folds, at(0.0, column.take(height), WIDTH, height));
        self.settings
            .setFrame(at(AROUND, column.take(LINE), WIDTH - AROUND, LINE));
        for control in [&self.fixed, &self.output, &self.delivery] {
            control.setHidden(!state.settings);
            if state.settings {
                let y = column.take(CONTROL_STEP) + CONTROL_STEP - CONTROL;
                control.setFrame(at(INDENT, y, WIDTH - INDENT, CONTROL));
            }
        }
        column.take(2.0 * GAP);
        let y = column.take(CONTROL);
        self.scope.setFrame(at(0.0, y, WIDTH, CONTROL));
        self.fit_window();
    }

    /// Lays the folding lines out below each other, each with its text where it is open, and returns
    /// the height of all of them.
    fn arrange_folds(&self, state: &State) -> f64 {
        let parts = || self.folded.iter().zip(&state.open);
        let opened = parts().filter(|(_, open)| **open);
        let whole = self.folded.len() as f64 * LINE
            + opened.map(|(part, _)| part.height() + GAP).sum::<f64>();
        let mut column = Column { left: whole };
        let width = WIDTH - AROUND - widgets::bar_width(self.board.mtm());
        for (part, open) in parts() {
            part.line
                .setFrame(at(AROUND, column.take(LINE), width, LINE));
            part.card.setHidden(!open);
            part.text.scroll.setHidden(!open);
            if *open {
                let (height, across) = (part.height(), AROUND + width - INDENT);
                let y = column.take(height);
                part.card.setFrame(at(INDENT, y, across, height));
                part.text.place(at(
                    INDENT + BETWEEN,
                    y + BETWEEN,
                    across - 2.0 * BETWEEN,
                    height - 2.0 * BETWEEN,
                ));
                column.take(GAP);
            }
        }
        whole
    }

    /// Puts the area of the folding lines, which are `whole` high together, into `frame`. It stays
    /// scrolled to where it was, unless a part that was just opened would not be seen.
    fn place_folds(&self, state: &State, whole: f64, frame: NSRect) {
        let Some(document) = self.folds.documentView() else {
            return;
        };
        let clip = self.folds.contentView();
        let before = clip.bounds();
        let above = document.frame().size.height - before.origin.y - before.size.height;
        self.folds.setFrame(frame);
        document.setFrameSize(NSSize::new(WIDTH, whole));
        if frame.size.height < whole {
            widgets::show_bar(&self.folds);
        } else {
            self.folds.setHasVerticalScroller(false);
        }
        let was_open = self.shown.borrow();
        let opened = (0..).zip(&self.folded).find(|(place, _)| {
            state.open.get(*place) == Some(&true) && was_open.open.get(*place) != Some(&true)
        });
        let hidden = whole - frame.size.height;
        let above = match opened {
            Some((_, part)) => {
                let (line, text) = (part.line.frame(), part.card.frame());
                let top = whole - line.origin.y - LINE;
                let bottom = whole - text.origin.y;
                above.max(bottom - frame.size.height).min(top)
            }
            None => above,
        }
        .clamp(0.0, hidden.max(0.0));
        clip.scrollToPoint(NSPoint::new(0.0, hidden - above));
        self.folds.reflectScrolledClipView(&clip);
    }

    /// Gives the window the height its content has now, downwards from its upper edge, and raises it
    /// where it would leave the screen.
    fn fit_window(&self) {
        let window = self.window();
        let before = window.frame();
        let top = before.origin.y + before.size.height;
        self.alert.layout();
        window.setFrameTopLeftPoint(NSPoint::new(before.origin.x, top));
        let screen = window
            .screen()
            .or_else(|| NSScreen::mainScreen(self.board.mtm()));
        if let Some(screen) = screen.filter(|_| window.isVisible()) {
            let lowest = screen.visibleFrame().origin.y;
            let frame = window.frame();
            if frame.origin.y < lowest {
                window.setFrameOrigin(NSPoint::new(frame.origin.x, lowest));
            }
        }
    }
}

/// Hands out room from the top down, as the distance from the lower edge, which AppKit counts from.
struct Column {
    left: f64,
}

impl Column {
    fn take(&mut self, height: f64) -> f64 {
        self.left -= height;
        self.left
    }
}

fn at(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}

fn is_on(button: &NSButton) -> bool {
    button.state() != NSControlStateValueOff
}

/// A button nobody sees, whose state changes when the Escape key is pressed.
fn escape(main: MainThreadMarker) -> Retained<NSButton> {
    let button = NSButton::new(main);
    button.setButtonType(NSButtonType::Toggle);
    button.setTransparent(true);
    button.setKeyEquivalent(&string("\u{1b}"));
    button
}

fn words<T>(choices: &[Choice<T>]) -> impl Iterator<Item = String> {
    choices.iter().map(|choice| choice.words.clone())
}

/// A control that offers `choices` and starts at the first.
fn control(
    main: MainThreadMarker,
    choices: impl IntoIterator<Item = String>,
) -> Retained<NSPopUpButton> {
    let control = NSPopUpButton::initWithFrame_pullsDown(
        NSPopUpButton::alloc(main),
        widgets::rectangle(0.0, WIDTH, CONTROL),
        false,
    );
    control.setFont(Some(&NSFont::systemFontOfSize(WORDS)));
    for words in choices {
        control.addItemWithTitle(&string(&in_order(&words)));
    }
    control.selectItemAtIndex(0);
    control
}

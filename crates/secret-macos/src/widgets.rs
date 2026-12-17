//! What the windows have in common.

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSApplication, NSBezierPath, NSBorderType, NSBox, NSBoxType,
    NSButton, NSButtonType, NSCellImagePosition, NSColor, NSControlSize, NSFloatingWindowLevel,
    NSFont, NSImage, NSImageSymbolConfiguration, NSImageView, NSLineBreakMode,
    NSMutableParagraphStyle, NSScrollView, NSScroller, NSScrollerStyle, NSTextAlignment,
    NSTextField, NSTextView, NSTitlePosition, NSView, NSWindow, NSWritingDirection,
};
use objc2_foundation::{NSPoint, NSRange, NSRect, NSSize, NSString};

use crate::drawn::in_order;
use crate::main_thread::on_main_queue;

/// What a text is, and so how it is set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Face {
    /// What somebody says.
    Words,
    /// What a program reads, where every character counts.
    Code,
}

impl Face {
    /// The height of one of its lines.
    pub(crate) const fn line(self) -> f64 {
        match self {
            Self::Words => 15.0,
            Self::Code => 13.0,
        }
    }

    fn font(self) -> Retained<NSFont> {
        match self {
            Self::Words => NSFont::systemFontOfSize(12.0),
            Self::Code => NSFont::monospacedSystemFontOfSize_weight(11.0, 0.0),
        }
    }
}

/// How far the rest of a line that does not fit is indented, so that it does not look like a line of
/// its own.
const WRAP_INDENT: f64 = 56.0;

pub(crate) fn string(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

pub(crate) fn rectangle(y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(0.0, y), NSSize::new(width, height))
}

/// A text to scroll through, which the person can select and copy, so nothing is added to it: letters that
/// are written from right to left are drawn so. None when the system gives no text view.
pub(crate) fn scrolling_text(
    main: MainThreadMarker,
    text: &str,
    frame: NSRect,
) -> Option<Retained<NSScrollView>> {
    let scroll = NSTextView::scrollableTextView(main);
    let view = scroll.documentView()?.downcast::<NSTextView>().ok()?;
    fill(&view, text, Face::Code);
    view.setSelectable(true);
    show_bar(&scroll);
    scroll.setFrame(frame);
    view.scrollRangeToVisible(NSRange::new(0, 0));
    Some(scroll)
}

/// Puts `text` into `view`, to be read only.
fn fill(view: &NSTextView, text: &str, face: Face) {
    let style = NSMutableParagraphStyle::new();
    style.setHeadIndent(WRAP_INDENT);
    // Otherwise the first letter of a line decides where it starts, and some letters start it at the right.
    style.setBaseWritingDirection(NSWritingDirection::LeftToRight);
    view.setDefaultParagraphStyle(Some(&style));
    view.setFont(Some(&face.font()));
    view.setTextColor(Some(&NSColor::textColor()));
    view.setString(&string(text));
    view.setEditable(false);
}

/// Gives `scroll` a bar that is always there, so that what goes on is seen to.
pub(crate) fn show_bar(scroll: &NSScrollView) {
    scroll.setHasVerticalScroller(true);
    scroll.setScrollerStyle(NSScrollerStyle::Legacy);
    scroll.setAutohidesScrollers(false);
}

/// How wide such a bar is.
pub(crate) fn bar_width(main: MainThreadMarker) -> f64 {
    NSScroller::scrollerWidthForControlSize_scrollerStyle(
        NSControlSize::Regular,
        NSScrollerStyle::Legacy,
        main,
    )
}

/// A text of a fixed width, whose height is known before it is shown, drawn in the order of its characters.
/// It cannot be selected, so every key is left to the window's buttons.
#[derive(Debug)]
pub(crate) struct TextBox {
    pub(crate) scroll: Retained<NSScrollView>,
    /// The height at which all of it is seen.
    pub(crate) whole: f64,
    pub(crate) face: Face,
    text: Retained<NSTextView>,
}

impl TextBox {
    pub(crate) fn new(main: MainThreadMarker, text: &str, face: Face, width: f64) -> Self {
        // The older of the two ways to lay text out measures all of it, and not only what is seen.
        let view = NSTextView::textViewUsingTextLayoutManager(false, main);
        view.setMinSize(NSSize::ZERO);
        view.setMaxSize(NSSize::new(f64::MAX, f64::MAX));
        view.setVerticallyResizable(true);
        view.setHorizontallyResizable(false);
        view.setTextContainerInset(NSSize::ZERO);
        view.setDrawsBackground(false);
        // Without a bar. Where one is needed it makes the text narrower, and so never low enough to fit.
        view.setFrame(rectangle(0.0, width, 0.0));
        fill(&view, &in_order(text), face);
        view.setSelectable(false);
        view.sizeToFit();

        let scroll = NSScrollView::initWithFrame(
            NSScrollView::alloc(main),
            rectangle(0.0, width, face.line()),
        );
        scroll.setBorderType(NSBorderType::NoBorder);
        scroll.setDrawsBackground(false);
        scroll.setDocumentView(Some(&view));
        Self {
            whole: view.frame().size.height,
            face,
            scroll,
            text: view,
        }
    }

    /// Puts the box into `frame`. Where that is lower than the whole text, a bar shows that it goes on.
    pub(crate) fn place(&self, frame: NSRect) {
        self.scroll.setFrame(frame);
        if frame.size.height < self.whole {
            show_bar(&self.scroll);
        } else {
            self.scroll.setHasVerticalScroller(false);
        }
        // A bar takes width from the text, whose lines break anew and may become more. Without this the
        // last of them could not be scrolled to.
        self.text.sizeToFit();
    }
}

/// A short text of the window's own, on one line, that stands back behind what it names.
pub(crate) fn label(main: MainThreadMarker, text: &str, size: f64) -> Retained<NSTextField> {
    let label = NSTextField::labelWithString(&string(text), main);
    label.setFont(Some(&NSFont::systemFontOfSize(size)));
    label.setTextColor(Some(&NSColor::secondaryLabelColor()));
    label
}

/// A quiet area with round corners, for what belongs together to lie on.
pub(crate) fn card(main: MainThreadMarker) -> Retained<NSBox> {
    let card = NSBox::new(main);
    card.setBoxType(NSBoxType::Custom);
    card.setTitlePosition(NSTitlePosition::NoTitle);
    card.setBorderWidth(0.0);
    card.setCornerRadius(8.0);
    card.setFillColor(&NSColor::quaternarySystemFillColor());
    card
}

/// A thin line between two rows.
pub(crate) fn divider(main: MainThreadMarker) -> Retained<NSBox> {
    let line = NSBox::new(main);
    line.setBoxType(NSBoxType::Separator);
    line
}

/// A line with an arrow before it that turns down at a click and back at the next. Its state says which
/// way it points: the button changes that itself, so nothing has to be called.
pub(crate) fn folding_line(main: MainThreadMarker, text: &str, size: f64) -> Retained<NSButton> {
    let arrow = |name, means| {
        NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &string(name),
            Some(&string(means)),
        )
    };
    let line = NSButton::new(main);
    line.setButtonType(NSButtonType::Toggle);
    line.setBordered(false);
    line.setFont(Some(&NSFont::systemFontOfSize(size)));
    line.setImage(arrow("chevron.right", "folded").as_deref());
    line.setAlternateImage(arrow("chevron.down", "open").as_deref());
    line.setImagePosition(NSCellImagePosition::ImageLeading);
    line.setAlignment(NSTextAlignment::Left);
    line.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    say(&line, text);
    line
}

/// Has a folding line say `text`, whichever way its arrow points, in the order of its characters.
pub(crate) fn say(line: &NSButton, text: &str) {
    let text = string(&in_order(text));
    line.setTitle(&text);
    line.setAlternateTitle(&text);
}

/// Shows a lock in place of the picture `alert` has.
pub(crate) fn show_lock(alert: &NSAlert) {
    let (Some(badge), Some(content)) = (lock_badge(), alert.window().contentView()) else {
        return;
    };
    for part in content.subviews() {
        if let Ok(picture) = part.downcast::<NSImageView>() {
            picture.setImage(Some(&badge));
        }
    }
}

/// A white lock on a square with round corners, the size an alert gives its picture.
fn lock_badge() -> Option<Retained<NSImage>> {
    const PICTURE: f64 = 64.0;
    const SQUARE: f64 = 48.0;
    const CORNER: f64 = 11.0;
    const LOCK: f64 = 26.0;

    let lock = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &string("lock.fill"),
        Some(&string("a lock")),
    )?;
    let white =
        NSImageSymbolConfiguration::configurationWithHierarchicalColor(&NSColor::whiteColor());
    let lock = lock.imageWithSymbolConfiguration(&white)?;
    let size = lock.size();
    let width = LOCK * size.width / size.height;
    let draw = RcBlock::new(move |_| {
        NSColor::controlAccentColor().setFill();
        let square = rectangle(0.0, SQUARE, SQUARE);
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(square, CORNER, CORNER).fill();
        let corner = NSPoint::new((SQUARE - width) / 2.0, (SQUARE - LOCK) / 2.0);
        lock.drawInRect(NSRect::new(corner, NSSize::new(width, LOCK)));
        Bool::YES
    });
    let picture = NSSize::new(PICTURE, PICTURE);
    Some(NSImage::imageWithSize_flipped_drawingHandler(
        picture, false, &draw,
    ))
}

/// A view that holds `views`.
pub(crate) fn panel(main: MainThreadMarker, frame: NSRect, views: &[&NSView]) -> Retained<NSView> {
    let panel = NSView::initWithFrame(NSView::alloc(main), frame);
    for view in views {
        panel.addSubview(view);
    }
    panel
}

/// Shows `alert` before every other window, with the keys going to `first`, and returns the place of
/// the button that was pressed. None when it was closed otherwise.
pub(crate) fn run(alert: &NSAlert, first: &NSView) -> Option<usize> {
    alert.layout();
    let window = alert.window();
    window.setLevel(NSFloatingWindowLevel);
    window.setInitialFirstResponder(Some(first));
    bring_to_front(&window);
    let pressed = alert.runModal();
    usize::try_from(pressed.checked_sub(NSAlertFirstButtonReturn)?).ok()
}

/// Puts `window` before the others and gives it the keys. The system makes an app active only while it
/// takes events, so that part is done from the loop that runs next, a modal window's own included.
pub(crate) fn bring_to_front(window: &NSWindow) {
    window.orderFrontRegardless();
    on_main_queue(|main| NSApplication::sharedApplication(main).activate());
}

use std::collections::BTreeSet;

use objc2::rc::Retained;
use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSControl, NSControlStateValueOff, NSControlStateValueOn, NSEvent,
    NSEventModifierFlags, NSEventType, NSLayoutManager, NSPopUpButton, NSScrollView,
    NSTextContainer, NSTextField, NSTextStorage, NSTextView, NSView,
};
use objc2_foundation::{NSAttributedString, NSPoint, NSRange, NSRect, NSSize, NSString};
use time::OffsetDateTime;
use yw_secret::model::{
    AbsolutePath, Approval, Argument, BoundFile, BoundUse, Declined, Delivery, Digest, Fixed,
    Found, Interpreter, Mapping, Mappings, Output, Permissions, ProcessId, ProcessIdentity, Reason,
    Scope, Script, SecretName, ShownText, UseRequest, UseRequestParts, VariableName,
};
use yw_secret::ports::ApprovalAsk;
use yw_secret_macos::{ApprovalPanel, ApprovalView};

type Check = fn(MainThreadMarker);

pub const ALL: [(&str, Check); 9] = [
    ("a_short_request_opens_low", a_short_request_opens_low),
    (
        "the_longest_request_with_all_of_it_open_stays_on_a_small_screen",
        the_longest_request_with_all_of_it_open_stays_on_a_small_screen,
    ),
    (
        "what_does_not_fit_scrolls_with_a_bar_that_stays",
        what_does_not_fit_scrolls_with_a_bar_that_stays,
    ),
    (
        "a_line_opens_its_part_in_place_and_folds_it_again",
        a_line_opens_its_part_in_place_and_folds_it_again,
    ),
    (
        "a_part_that_opens_below_the_lines_that_are_seen_comes_into_sight",
        a_part_that_opens_below_the_lines_that_are_seen_comes_into_sight,
    ),
    (
        "the_answer_is_what_the_controls_say_and_none_that_the_window_had_not_put_into_words",
        the_answer_is_what_the_controls_say_and_none_that_the_window_had_not_put_into_words,
    ),
    (
        "the_words_for_the_loosest_choices_are_not_cut",
        the_words_for_the_loosest_choices_are_not_cut,
    ),
    ("return_and_escape_refuse", return_and_escape_refuse),
    (
        "every_text_is_drawn_in_the_order_of_its_characters",
        every_text_is_drawn_in_the_order_of_its_characters,
    ),
];

/// The height a small screen leaves for windows.
const SMALL_SCREEN: f64 = 560.0;
const LARGE_SCREEN: f64 = 1080.0;

/// The places of the buttons.
const REFUSE: usize = 0;
const ALLOW: usize = 1;

const SEND: &str = "/opt/tools/send.sh";

fn path(text: &str) -> AbsolutePath {
    AbsolutePath::parse(text).unwrap()
}

fn file(at: &str) -> BoundFile {
    BoundFile {
        real_path: path(at),
        digest: Digest::of(at.as_bytes()),
    }
}

/// The window's content for the script at `program` with `arguments`, `secrets` of them, and `reason`.
fn view(
    program: &str,
    secrets: usize,
    arguments: Vec<Argument>,
    script: &str,
    reason: &str,
    task: Option<&ProcessIdentity>,
) -> ApprovalView {
    let request = UseRequest::new(UseRequestParts {
        program: "send".to_owned(),
        arguments: arguments
            .iter()
            .map(|argument| argument.text().to_owned())
            .collect(),
        folder: path("/work"),
        mappings: Mappings::new((1..=secrets).map(|number| Mapping {
            variable: VariableName::parse(&format!("TOKEN_{number}")).unwrap(),
            secret: SecretName::parse(&format!("token-{number}")).unwrap(),
        }))
        .unwrap(),
        bind: Vec::new(),
        asker: None,
    })
    .unwrap();
    let found = Found {
        program: file(program),
        script: Some(Script {
            interpreter: Interpreter {
                file: file("/bin/bash"),
                argument: None,
            },
            text: ShownText::of(script.as_bytes(), script.len() as u64),
        }),
        arguments,
        folder: path("/work"),
        bound: Vec::new(),
    };
    ApprovalView::of(&ApprovalAsk {
        bound: &BoundUse::new(&request, Fixed::All, found).unwrap(),
        reason: &Reason::parse(reason).unwrap(),
        task,
    })
}

fn short() -> ApprovalView {
    let arguments = ["--target", "one.example.com"].map(Argument::plain);
    view(
        SEND,
        1,
        arguments.to_vec(),
        "#!/bin/bash\nsend it\n",
        "The release needs it.",
        None,
    )
}

/// The most a request can ask to show: every argument names a file, and every text is long.
fn long() -> ApprovalView {
    let words = "word ".repeat(20);
    let text = "a line of text\n".repeat(200);
    let arguments = (0..UseRequest::MAX_ARGUMENTS).map(|number| {
        Argument::naming(
            format!("{words}{number}"),
            file(&format!("/work/{number}.txt")),
            ShownText::of(text.as_bytes(), text.len() as u64),
        )
    });
    view(
        SEND,
        Mappings::MAX,
        arguments.collect(),
        &text,
        &"\u{202e}".repeat(Reason::MAX_CHARS),
        Some(&ProcessIdentity {
            id: ProcessId::new(99_999).unwrap(),
            started: OffsetDateTime::UNIX_EPOCH,
            program: Some(path("/opt/agent")),
        }),
    )
}

/// The words of a drawn `text`, without what holds them in their order.
fn said(text: &NSString) -> String {
    text.to_string().replace(['\u{202d}', '\u{202c}'], "")
}

/// Where each UTF-16 unit of `title` stands when it is laid out as a control draws it, on one line.
fn places_in(title: &NSAttributedString) -> Vec<f64> {
    let (storage, layout) = (NSTextStorage::new(), NSLayoutManager::new());
    storage.setAttributedString(title);
    let line = NSSize::new(10_000.0, 100.0);
    let container = NSTextContainer::initWithSize(NSTextContainer::alloc(), line);
    layout.addTextContainer(&container);
    storage.addLayoutManager(&layout);
    let places = (0..title.length()).map(|unit| {
        let glyph = NSRange::new(layout.glyphIndexForCharacterAtIndex(unit), 1);
        let place = layout.boundingRectForGlyphRange_inTextContainer(glyph, &container);
        place.origin.x
    });
    places.collect()
}

/// The views of one class in a window, from the top of the hierarchy down.
fn all<T: objc2::DowncastTarget>(within: &NSView) -> Vec<Retained<T>> {
    let mut found = Vec::new();
    for view in within.subviews() {
        let inner = all(&view);
        found.extend(view.downcast::<T>().ok());
        found.extend(inner);
    }
    found
}

/// A window and what a person finds in it.
struct Seen {
    panel: ApprovalPanel,
    content: Retained<NSView>,
}

impl Seen {
    fn new(main: MainThreadMarker, view: ApprovalView, screen: f64) -> Self {
        let panel = ApprovalPanel::new(main, view, screen).unwrap();
        let content = panel.window().contentView().unwrap();
        Self { panel, content }
    }

    fn height(&self) -> f64 {
        self.panel.window().frame().size.height
    }

    /// The button whose title starts with `start`.
    fn button(&self, start: &str) -> Retained<NSButton> {
        let mut buttons = all::<NSButton>(&self.content).into_iter();
        let found = buttons.find(|button| said(&button.title()).starts_with(start));
        found.unwrap_or_else(|| panic!("no button says {start}"))
    }

    /// The controls that offer choices: the arguments, the output, the delivery, and how long.
    fn choices(&self) -> [Retained<NSPopUpButton>; 4] {
        all(&self.content).try_into().unwrap()
    }

    /// The box that holds `text`.
    fn text(&self, text: &str) -> Retained<NSScrollView> {
        let mut texts = all::<NSTextView>(&self.content).into_iter();
        let found = texts.find(|view| said(&view.string()).contains(text));
        let found = found.unwrap_or_else(|| panic!("no text says {text}"));
        found.enclosingScrollView().unwrap()
    }

    /// Whether `view` is seen whole, not folded away nor scrolled out of sight nor outside the window.
    fn shows(&self, view: &NSView) -> bool {
        let in_window = view.convertRect_toView(view.bounds(), Some(&self.content));
        !view.isHiddenOrHasHiddenAncestor()
            && holds(view.visibleRect(), view.bounds())
            && holds(self.content.bounds(), in_window)
    }
}

/// Whether `inner` lies within `outer`.
fn holds(outer: NSRect, inner: NSRect) -> bool {
    inner.origin.x >= outer.origin.x
        && inner.origin.y >= outer.origin.y
        && inner.origin.x + inner.size.width <= outer.origin.x + outer.size.width
        && inner.origin.y + inner.size.height <= outer.origin.y + outer.size.height
}

fn a_short_request_opens_low(main: MainThreadMarker) {
    let seen = Seen::new(main, short(), LARGE_SCREEN);

    assert!(seen.height() <= 420.0, "{}", seen.height());
    for text in [
        "token-1 as TOKEN_1",
        "send.sh --target",
        "The release needs it.",
    ] {
        assert!(seen.shows(&seen.text(text)), "{text}");
    }
    for line in ["Checked", "The script", "Settings"] {
        assert!(seen.shows(&seen.button(line)), "{line}");
    }
}

fn the_longest_request_with_all_of_it_open_stays_on_a_small_screen(main: MainThreadMarker) {
    let seen = Seen::new(main, long(), SMALL_SCREEN);
    let checked = seen.button("Checked");
    assert!(seen.shows(&checked), "however many files are named");
    for button in all::<NSButton>(&seen.content) {
        let title = said(&button.title());
        if ["Checked", "The ", "Settings"]
            .iter()
            .any(|start| title.starts_with(start))
        {
            button.setState(NSControlStateValueOn);
        }
    }

    seen.panel.look(main);

    assert!(seen.height() <= SMALL_SCREEN, "{}", seen.height());
    for button in ["Don’t allow", "Allow", "Settings"] {
        assert!(seen.shows(&seen.button(button)), "{button}");
    }
    for control in seen.choices() {
        assert!(seen.shows(&control), "{control:?}");
    }
}

fn what_does_not_fit_scrolls_with_a_bar_that_stays(main: MainThreadMarker) {
    let bars = |view, texts: [&str; 4]| {
        let seen = Seen::new(main, view, LARGE_SCREEN);
        let line = seen.button("The script");
        line.setState(NSControlStateValueOn);
        seen.panel.look(main);
        let lines = line.enclosingScrollView().unwrap();
        let boxes = texts.map(|text| seen.text(text)).into_iter().chain([lines]);
        let stay = boxes.map(|scroll| {
            let whole = scroll.documentView().unwrap().frame().size;
            let shown = scroll.contentView().bounds().size;
            let overflows = whole.height > shown.height;
            assert_eq!(
                overflows,
                scroll.hasVerticalScroller(),
                "{whole:?} in {shown:?}"
            );
            if let Ok(text) = scroll.documentView().unwrap().downcast::<NSTextView>() {
                assert_eq!(
                    text.frame().size.width,
                    shown.width,
                    "nothing is under the bar"
                );
                let height = text.frame().size.height;
                text.sizeToFit();
                assert_eq!(text.frame().size.height, height, "all of it can be reached");
            }
            overflows && !scroll.autohidesScrollers()
        });
        stay.collect::<Vec<_>>()
    };

    // The secrets, the command, the reason, the script's text, and the lines that fold.
    let first = [
        "token-1 as",
        "send.sh --target",
        "The release",
        "#!/bin/bash",
    ];
    assert_eq!(bars(short(), first), [false; 5]);
    let first = [
        "token-1 as",
        "send.sh 'word",
        "⟨U+202E⟩",
        "send.sh\n  1  a line",
    ];
    assert_eq!(bars(long(), first), [true; 5]);
}

fn a_line_opens_its_part_in_place_and_folds_it_again(main: MainThreadMarker) {
    let seen = Seen::new(main, short(), LARGE_SCREEN);
    let top = || {
        let frame = seen.panel.window().frame();
        frame.origin.y + frame.size.height
    };
    let (line, text) = (seen.button("The script"), seen.text("#!/bin/bash"));
    let (settings, [fixed, ..]) = (seen.button("Settings"), seen.choices());
    let (closed, at) = (seen.height(), top());
    assert!(!seen.shows(&text) && !seen.shows(&fixed));

    line.setState(NSControlStateValueOn);
    settings.setState(NSControlStateValueOn);
    seen.panel.look(main);

    assert!(seen.shows(&text) && seen.shows(&fixed));
    assert!(!seen.shows(&seen.text("It is a script, read by")));
    assert!(seen.height() > closed);
    assert_eq!(top(), at, "the window grows downwards");

    line.setState(NSControlStateValueOff);
    settings.setState(NSControlStateValueOff);
    seen.panel.look(main);

    assert!(!seen.shows(&text) && !seen.shows(&fixed));
    assert_eq!(seen.height(), closed);
}

fn a_part_that_opens_below_the_lines_that_are_seen_comes_into_sight(main: MainThreadMarker) {
    let seen = Seen::new(main, long(), LARGE_SCREEN);
    let line = seen.button("The file of argument 4,");
    let text = seen.text("/work/3.txt\n  1  a line");

    line.setState(NSControlStateValueOn);
    seen.panel.look(main);

    assert!(seen.shows(&line) && seen.shows(&text));
}

fn the_answer_is_what_the_controls_say_and_none_that_the_window_had_not_put_into_words(
    main: MainThreadMarker,
) {
    let seen = Seen::new(main, short(), LARGE_SCREEN);
    let strict = Approval {
        scope: Scope::Once,
        fixed: Fixed::All,
        permissions: Permissions {
            delivery: Delivery::Descriptor,
            output: Output::Private,
        },
    };
    assert_eq!(seen.panel.answer(ALLOW), Ok(strict));
    assert_eq!(seen.panel.answer(REFUSE), Err(Declined::Refused));

    let [fixed, output, delivery, scope] = seen.choices();
    let first = Fixed::First(1.try_into().unwrap());
    let permitting = |output, delivery| Approval {
        permissions: Permissions { delivery, output },
        ..strict
    };
    for (control, place, approval) in [
        (
            &fixed,
            2,
            Approval {
                fixed: first,
                ..strict
            },
        ),
        (
            &output,
            1,
            permitting(Output::Returned, Delivery::Descriptor),
        ),
        (
            &delivery,
            1,
            permitting(Output::Private, Delivery::Environment),
        ),
        (
            &scope,
            1,
            Approval {
                scope: Scope::Always,
                ..strict
            },
        ),
    ] {
        control.selectItemAtIndex(place);
        assert_eq!(seen.panel.answer(ALLOW), Err(Declined::Unavailable));
        seen.panel.look(main);
        assert_eq!(seen.panel.answer(ALLOW), Ok(approval));
        control.selectItemAtIndex(0);
        seen.panel.look(main);
    }

    fixed.selectItemAtIndex(2);
    for control in [&output, &delivery, &scope] {
        control.selectItemAtIndex(1);
    }
    seen.panel.look(main);
    assert_eq!(
        said(&seen.button("Settings").title()),
        "Settings: the first argument, then anything; output comes back to the asker; values in \
         the environment"
    );
    assert_eq!(
        said(&scope.titleOfSelectedItem().unwrap()),
        "Always: this run with any arguments after the first, any task, until you revoke it or set one \
         of its secrets"
    );

    scope.selectItemAtIndex(-1);
    seen.panel.look(main);
    assert_eq!(seen.panel.answer(ALLOW), Err(Declined::Unavailable));
}

fn the_words_for_the_loosest_choices_are_not_cut(main: MainThreadMarker) {
    let seen = Seen::new(main, long(), LARGE_SCREEN);
    let settings = seen.button("Settings");
    let [fixed, output, delivery, scope] = seen.choices();
    settings.setState(NSControlStateValueOn);
    // Of the most arguments there can be, all but one: the longest words.
    fixed.selectItemAtIndex(2);
    output.selectItemAtIndex(1);
    delivery.selectItemAtIndex(1);

    // For the task, and always.
    for how_long in [1, 2] {
        scope.selectItemAtIndex(how_long);
        seen.panel.look(main);

        let controls: [&NSControl; 5] = [&settings, &fixed, &output, &delivery, &scope];
        for control in controls {
            let wanted = control.intrinsicContentSize().width;
            let given = control.frame().size.width;
            assert!(wanted <= given, "{wanted} in {given}: {control:?}");
        }
    }
}

fn return_and_escape_refuse(main: MainThreadMarker) {
    let seen = Seen::new(main, short(), LARGE_SCREEN);
    let window = seen.panel.window();
    let default = window.defaultButtonCell().unwrap().title().to_string();
    assert_eq!(default, "Don’t allow");
    assert!(!seen.panel.is_escaped());

    let escape = NSString::from_str("\u{1b}");
    let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
        NSEventType::KeyDown,
        NSPoint::ZERO,
        NSEventModifierFlags::empty(),
        0.0,
        window.windowNumber(),
        None,
        &escape,
        &escape,
        false,
        53,
    );
    window.sendEvent(&event.unwrap());

    assert!(seen.panel.is_escaped());
}

/// By themselves, letters that are written from right to left turn each other round, and the numbers and
/// the arguments between them: the person would approve what the program does not get.
fn every_text_is_drawn_in_the_order_of_its_characters(main: MainThreadMarker) {
    const LETTER: u16 = 0x5e9;
    const LINE_FEED: u16 = 0xa;
    /// These take no room, and where they stand says nothing.
    const UNSEEN: [u16; 2] = [0x202d, 0x202c];
    const ROUND: &str = "\u{5e9}\u{5dc} 100 5 \u{5d1}";
    let at = format!("/opt/{ROUND}");
    let mut arguments: Vec<_> = ROUND.split(' ').map(Argument::plain).collect();
    let text = ShownText::of(ROUND.as_bytes(), ROUND.len() as u64);
    arguments.push(Argument::naming(ROUND, file(&at), text));
    let agent = ProcessIdentity {
        id: ProcessId::new(99_999).unwrap(),
        started: OffsetDateTime::UNIX_EPOCH,
        program: Some(path(&at)),
    };
    let script = format!("#!/bin/bash\n{ROUND}\n");
    let view = view(&at, 1, arguments, &script, ROUND, Some(&agent));
    let seen = Seen::new(main, view, LARGE_SCREEN);
    let [fixed, _, _, scope] = seen.choices();

    // As the window opens, and once it was worded anew.
    for choice in [0, 1] {
        fixed.selectItemAtIndex(choice);
        seen.panel.look(main);

        let mut drawn = Vec::new();
        for text in all::<NSTextView>(&seen.content) {
            let place = |unit| {
                text.accessibilityFrameForRange(NSRange::new(unit, 1))
                    .origin
                    .x
            };
            let places: Vec<_> = (0..text.string().length()).map(place).collect();
            drawn.push((text.string(), places));
        }
        let questions = all::<NSTextField>(&seen.content);
        let questions = questions.iter().map(|text| text.attributedStringValue());
        let lines = all::<NSButton>(&seen.content);
        let lines = lines
            .iter()
            .flat_map(|line| [line.attributedTitle(), line.attributedAlternateTitle()]);
        let reaches = (0..scope.numberOfItems()).map(|place| {
            scope.selectItemAtIndex(place);
            scope.attributedTitle()
        });
        for title in questions.chain(lines).chain(reaches) {
            drawn.push((title.string(), places_in(&title)));
        }
        scope.selectItemAtIndex(0);

        let (mut texts, mut turned) = (BTreeSet::new(), Vec::new());
        for (text, places) in drawn {
            let units: Vec<u16> = text.to_string().encode_utf16().collect();
            let units: Vec<_> = units.into_iter().zip(places).collect();
            for line in units.split(|(unit, _)| *unit == LINE_FEED) {
                let seen = line.iter().filter(|(unit, _)| !UNSEEN.contains(unit));
                let (line, places): (Vec<_>, Vec<_>) = seen.copied().unzip();
                if line.contains(&LETTER) {
                    texts.insert(said(&text));
                    if !places.is_sorted() {
                        turned.push(String::from_utf16_lossy(&line));
                    }
                }
            }
        }
        assert_eq!(turned, [""; 0]);
        // The question, the command, the reason, the lines of the script and of the argument's file,
        // their texts, what was checked, and how long the task lasts.
        assert_eq!(texts.len(), 9, "{texts:#?}");
    }
}

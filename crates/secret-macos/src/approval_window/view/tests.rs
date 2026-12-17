use std::num::NonZeroUsize;

use time::OffsetDateTime;
use yw_secret::model::{
    AbsolutePath, Approval, Argument, BoundFile, BoundUse, Declined, Delivery, Digest, Fixed,
    Found, Interpreter, Mapping, Mappings, Output, Permissions, ProcessId, ProcessIdentity, Reason,
    Scope, Script, SecretName, ShownText, UseRequest, UseRequestParts, VariableName,
};
use yw_secret::ports::ApprovalAsk;

use super::{ALLOW, ApprovalView, Picked, REFUSE};

/// What turns the characters after it round.
const TURN: &str = "\u{202e}";

fn path(text: &str) -> AbsolutePath {
    AbsolutePath::parse(text).unwrap()
}

fn file(at: &str) -> BoundFile {
    BoundFile {
        real_path: path(at),
        digest: Digest::of(at.as_bytes()),
    }
}

fn whole(text: &str) -> ShownText {
    ShownText::of(text.as_bytes(), text.len() as u64)
}

/// A request for one secret.
fn request(arguments: Vec<String>) -> UseRequestParts {
    UseRequestParts {
        program: "deploy".to_owned(),
        arguments,
        folder: path("/work"),
        mappings: Mappings::new([Mapping {
            variable: VariableName::parse("API_TOKEN").unwrap(),
            secret: SecretName::parse("api-token").unwrap(),
        }])
        .unwrap(),
        bind: Vec::new(),
        asker: None,
    }
}

/// A use of one secret, every argument fixed. `mark` is in every text the asker can choose.
fn bound(mark: &str, arguments: Vec<Argument>) -> BoundUse {
    let texts = arguments.iter().map(|argument| argument.text().to_owned());
    bound_for(request(texts.collect()), mark, arguments)
}

fn bound_for(parts: UseRequestParts, mark: &str, arguments: Vec<Argument>) -> BoundUse {
    let request = UseRequest::new(parts).unwrap();
    let found = Found {
        program: file(&format!("/opt/tools/deploy{mark}.sh")),
        script: Some(Script {
            interpreter: Interpreter {
                file: file(&format!("/bin/bash{mark}")),
                argument: Some(format!("-e{mark}")),
            },
            text: whole(&format!("#!/bin/bash -e\nsend{mark} it\n")),
        }),
        arguments,
        folder: path(&format!("/work/widgets{mark}")),
        bound: vec![file(&format!("/etc/tool{mark}.conf"))],
    };
    BoundUse::new(&request, Fixed::All, found).unwrap()
}

fn arguments(mark: &str) -> Vec<Argument> {
    vec![
        Argument::plain(format!("--target{mark}")),
        Argument::naming(
            format!("hosts{mark}.conf"),
            file(&format!("/work/real{mark}-hosts.conf")),
            whole(&format!("first{mark}.example.com")),
        ),
    ]
}

fn task(mark: &str) -> ProcessIdentity {
    ProcessIdentity {
        id: ProcessId::new(4321).unwrap(),
        started: OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap(),
        program: Some(path(&format!("/opt/agent{mark}"))),
    }
}

fn view(bound: &BoundUse, reason: &str, task: Option<&ProcessIdentity>) -> ApprovalView {
    ApprovalView::of(&ApprovalAsk {
        bound,
        reason: &Reason::parse(reason).unwrap(),
        task,
    })
}

/// The folded part whose line starts with `start`.
fn folded<'a>(view: &'a ApprovalView, start: &str) -> &'a str {
    let part = view.folded.iter().find(|part| part.line.starts_with(start));
    &part
        .unwrap_or_else(|| panic!("{start} in {:#?}", view.folded))
        .text
}

#[test]
fn the_question_names_the_secret_or_says_how_many_there_are() {
    let question = |mappings: &[(&str, &str)]| {
        let mut parts = request(Vec::new());
        parts.mappings = Mappings::new(mappings.iter().map(|(variable, secret)| Mapping {
            variable: VariableName::parse(variable).unwrap(),
            secret: SecretName::parse(secret).unwrap(),
        }))
        .unwrap();
        view(&bound_for(parts, "", Vec::new()), "why", None).question
    };

    assert_eq!(
        question(&[("A", "deploy-token"), ("B", "deploy-token")]),
        "Let “deploy.sh” use “deploy-token”?"
    );
    assert_eq!(
        question(&[("A", "deploy-token"), ("B", "api-token")]),
        "Let “deploy.sh” use 2 secrets?"
    );
}

#[test]
fn the_secrets_the_command_and_the_asker_s_reason_are_open_each_in_a_row_of_its_own() {
    let view = view(&bound("", arguments("")), "the release needs it", None);

    let rows: Vec<_> = view
        .rows
        .iter()
        .map(|row| (row.label, &*row.text))
        .collect();
    assert_eq!(
        rows,
        [
            ("Secret", "api-token as API_TOKEN"),
            ("Runs", "/opt/tools/deploy.sh --target hosts.conf"),
            ("Asker’s reason", "the release needs it"),
        ]
    );
}

#[test]
fn the_command_is_whole_and_quoted_as_a_shell_reads_it() {
    let long = "x".repeat(1200);
    let given = [
        "--name=a/b.c",
        &long,
        "",
        "two words",
        "it's",
        "two\nlines",
        "$HOME",
        "=ls",
    ];

    let view = view(&bound("", given.map(Argument::plain).to_vec()), "why", None);

    assert_eq!(
        view.rows[1].text,
        format!(
            "/opt/tools/deploy.sh --name=a/b.c {long} '' 'two words' 'it'\\''s' \
             'two⟨line feed⟩lines' '$HOME' '=ls'"
        )
    );
}

#[test]
fn everything_that_was_checked_is_folded_under_a_line_that_names_it() {
    let view = view(&bound("", arguments("")), "why", Some(&task("")));

    let checked = &view.folded[0];
    assert_eq!(
        checked.line,
        "Checked: program, interpreter, folder, 2 arguments, 1 bound file, what “For this task” \
         covers"
    );
    let mut rest = checked.text.as_str();
    for expected in [
        "/opt/tools/deploy.sh",
        "/bin/bash",
        "-e",
        "/work/widgets",
        "--target",
        "hosts.conf",
        "/work/real-hosts.conf",
        "/etc/tool.conf",
        "/opt/agent",
        "4321",
        "2027-01-15 08:00:00",
    ] {
        let Some((_, after)) = rest.split_once(expected) else {
            panic!(
                "{expected} is missing, or out of its place, in:\n{}",
                checked.text
            );
        };
        rest = after;
    }
}

#[test]
fn each_argument_is_whole_on_a_line_of_its_own_and_an_empty_one_is_seen() {
    let long = "x".repeat(1200);
    let given = ["--first", long.as_str(), "", "two\nlines"];
    let view = view(&bound("", given.map(Argument::plain).to_vec()), "why", None);

    let lines: Vec<&str> = folded(&view, "Checked")
        .lines()
        .skip_while(|line| !line.starts_with("4 arguments"))
        .skip(1)
        .take(4)
        .map(str::trim_start)
        .collect();

    assert_eq!(
        lines,
        [
            "1  --first".to_owned(),
            format!("2  {long}"),
            "3  ⟨empty⟩".to_owned(),
            "4  two⟨line feed⟩lines".to_owned(),
        ]
    );
}

/// A program that writes its result into a file it was given would lose it.
#[test]
fn a_file_argument_is_said_to_be_a_copy_once_after_them_all_and_only_where_there_is_one() {
    let naming = |name: &str| Argument::naming(name, file(&format!("/work/{name}")), whole("text"));
    let given = |arguments| {
        let view = view(&bound("", arguments), "why", None);
        let (_, rest) = folded(&view, "Checked")
            .split_once("/work/widgets\n\n")
            .unwrap();
        rest.split_once("\n\n").unwrap().0.to_owned()
    };

    assert_eq!(
        given(vec![
            naming("a.txt"),
            Argument::plain("-o"),
            naming("b.txt")
        ]),
        "3 arguments\n\
         \u{20} 1  a.txt\n\
         \u{20}    which is the file /work/a.txt\n\
         \u{20} 2  -o\n\
         \u{20} 3  b.txt\n\
         \u{20}    which is the file /work/b.txt\n\
         \u{20} Where your account could change such a file, the program gets a private copy, which it can \
         read but not write to, and which is deleted after the run."
    );
    assert_eq!(given(vec![Argument::plain("-o")]), "1 argument\n  1  -o");
}

#[test]
fn each_text_is_folded_under_a_line_that_says_whose_it_is_how_long_and_what_is_not_shown() {
    let naming = |name: &str, shown| Argument::naming(name, file(&format!("/work/{name}")), shown);
    let view = view(
        &bound(
            "",
            vec![
                naming("one.txt", whole("only\n")),
                Argument::plain("--plain"),
                naming("long.sh", ShownText::of(b"echo start\necho on\n", 2019)),
                naming("picture.png", ShownText::of(&[0x89, 0xff], 2)),
                naming("nothing.txt", whole("")),
            ],
        ),
        "why",
        None,
    );

    let texts: Vec<_> = view.folded[1..]
        .iter()
        .map(|part| (&*part.line, &*part.text))
        .collect();
    assert_eq!(
        texts,
        [
            (
                "The script, 2 lines: “deploy.sh”",
                "/opt/tools/deploy.sh\n1  #!/bin/bash -e\n2  send it",
            ),
            (
                "The file of argument 1, 1 line: “one.txt”",
                "/work/one.txt\n1  only",
            ),
            (
                "The file of argument 3, 2 lines, 2000 of its 2019 bytes are not shown: “long.sh”",
                "/work/long.sh\n1  echo start\n2  echo on\n2000 of its 2019 bytes are not shown.",
            ),
            (
                "The file of argument 4, not text, its 2 bytes are not shown: “picture.png”",
                "/work/picture.png\nIt is not text, so its 2 bytes are not shown.",
            ),
            (
                "The file of argument 5, empty: “nothing.txt”",
                "/work/nothing.txt\nIt is empty.",
            ),
        ]
    );
}

#[test]
fn no_text_the_asker_can_choose_is_shown_as_it_is_when_it_misleads() {
    let view = view(
        &bound(TURN, arguments(TURN)),
        &format!("because{TURN}"),
        Some(&task(TURN)),
    );

    let rows = view.rows.iter().map(|row| row.text.clone());
    let parts = view.folded.iter();
    let parts = parts.flat_map(|part| [part.line.clone(), part.text.clone()]);
    let reaches = view.reaches(Picked::default());
    let shown: Vec<String> = std::iter::once(view.question.clone())
        .chain(rows)
        .chain(parts)
        .chain(reaches)
        .collect();

    for text in &shown {
        assert!(!text.contains(TURN), "{text}");
    }
    let named = |text: &String| text.matches("⟨U+202E⟩").count();
    assert_eq!(
        shown.iter().map(named).collect::<Vec<_>>(),
        [
            1, // the question
            0, 3, 1, // the secret, the program with two arguments, the reason
            // What was checked: the program, the interpreter and its argument, the folder, two arguments
            // and a file, the bound file, the process of the task.
            0, 9, //
            1, 2, // the script: its name; its path and its text
            1, 2, // the file of an argument, likewise
            0, 1, 0, // only the process of the task has a name
        ]
    );
}

#[test]
fn a_long_name_is_cut_where_it_could_push_other_words_away_and_whole_inside() {
    let long = "n".repeat(200);
    let blown_up = TURN.repeat(80);
    let naming = |name: &str| Argument::naming("x", file(&format!("/work/{name}")), whole("text"));

    let view = view(
        &bound(&long, vec![naming(&blown_up)]),
        "why",
        Some(&task(&long)),
    );

    let task = view.reaches(Picked::default())[1].clone();
    let lines = view.folded.iter().map(|part| part.line.clone());
    for line in lines.chain([view.question.clone(), task]) {
        assert!(line.chars().count() < 120, "{line}");
    }
    assert!(view.question.contains("nnn…”"), "{}", view.question);
    let script = folded(&view, "The script");
    assert!(
        script.contains(&format!("/opt/tools/deploy{long}.sh")),
        "{script}"
    );
}

#[test]
fn the_window_starts_at_the_strict_choices_and_says_what_they_are() {
    let view = view(&bound("", arguments("")), "why", Some(&task("")));
    let start = Picked::default();

    assert_eq!(
        view.approval(ALLOW, start),
        Ok(Approval {
            scope: Scope::Once,
            fixed: Fixed::All,
            permissions: Permissions {
                delivery: Delivery::Descriptor,
                output: Output::Private,
            },
        })
    );
    assert_eq!(
        view.settings(start),
        "Settings: exactly these 2 arguments; output stays private; values through a descriptor"
    );
}

#[test]
fn a_choice_in_one_control_changes_that_alone_and_the_line_of_the_settings_says_so() {
    let view = view(&bound("", arguments("")), "why", None);
    let start = Picked::default();
    let strict = view.approval(ALLOW, start).unwrap();
    let fixed: Vec<Fixed> = view.fixed.iter().map(|choice| choice.value).collect();
    let first = |count| Fixed::First(NonZeroUsize::new(count).unwrap());

    assert_eq!(fixed, [Fixed::All, first(2), first(1)]);
    for (picked, approval, line) in [
        (
            Picked { fixed: 2, ..start },
            Approval {
                fixed: first(1),
                ..strict
            },
            "Settings: the first argument, then anything; output stays private; values through a \
             descriptor",
        ),
        (
            Picked { output: 1, ..start },
            Approval {
                permissions: Permissions {
                    output: Output::Returned,
                    ..strict.permissions
                },
                ..strict
            },
            "Settings: exactly these 2 arguments; output comes back to the asker; values through a \
             descriptor",
        ),
        (
            Picked {
                delivery: 1,
                ..start
            },
            Approval {
                permissions: Permissions {
                    delivery: Delivery::Environment,
                    ..strict.permissions
                },
                ..strict
            },
            "Settings: exactly these 2 arguments; output stays private; values in the environment",
        ),
    ] {
        assert_eq!(view.approval(ALLOW, picked), Ok(approval));
        assert_eq!(view.settings(picked), line);
    }
}

#[test]
fn each_choice_of_how_long_says_how_far_it_reaches_and_means_that() {
    let bound = bound("", arguments(""));
    let process = task("");
    let start = Picked::default();
    let loose = Picked { fixed: 1, ..start };

    let view_of = |task| view(&bound, "why", task);
    let with_task = view_of(Some(&process));
    assert_eq!(
        with_task.reaches(start),
        [
            "Only this time: this run",
            "For this task: this same run, until process 4321 ends (“agent”)",
            "Always: this same run, any task, until you revoke it or set one of its secrets",
        ]
    );
    assert_eq!(
        with_task.reaches(loose),
        [
            "Only this time: this run",
            "For this task: this run with any arguments after the first 2, until process \
             4321 ends (“agent”)",
            "Always: this run with any arguments after the first 2, any task, until you revoke it \
             or set one of its secrets",
        ]
    );
    let without = view_of(None);
    for (view, scopes) in [
        (&with_task, &[Scope::Once, Scope::Task, Scope::Always][..]),
        // No process, nothing to tie a rule for the task to.
        (&without, &[Scope::Once, Scope::Always][..]),
    ] {
        let chosen: Vec<Scope> = (0..view.reaches(start).len())
            .map(|scope| {
                view.approval(ALLOW, Picked { scope, ..start })
                    .unwrap()
                    .scope
            })
            .collect();
        assert_eq!(chosen, scopes);
    }
}

/// An update deletes the file of a program that runs on. The rule can be tied to it all the same, and the
/// person has nothing but its number and its start to know it by.
#[test]
fn a_task_whose_program_is_not_known_any_more_is_offered_and_says_so() {
    let process = ProcessIdentity {
        program: None,
        ..task("")
    };
    let view = view(&bound("", arguments("")), "why", Some(&process));

    assert_eq!(
        view.reaches(Picked::default())[1],
        "For this task: this same run, until process 4321 ends (its program is not known any more)"
    );
    let checked = &view.folded[0].text;
    let (_, task) = checked
        .split_once("covers everything started under")
        .unwrap();
    for expected in ["a program that is not known any more", "4321", "08:00:00"] {
        assert!(task.contains(expected), "{expected}: {task}");
    }
}

#[test]
fn an_answer_the_window_does_not_offer_allows_nothing() {
    let view = view(&bound("", Vec::new()), "why", None);
    let start = Picked::default();

    assert!(view.approval(ALLOW, start).is_ok());
    assert_eq!(view.approval(REFUSE, start), Err(Declined::Refused));
    for (button, picked) in [
        (2, start),
        // With no argument there is none to keep.
        (ALLOW, Picked { fixed: 1, ..start }),
        (ALLOW, Picked { output: 2, ..start }),
        (
            ALLOW,
            Picked {
                delivery: 2,
                ..start
            },
        ),
        // Without a process there are two.
        (ALLOW, Picked { scope: 2, ..start }),
    ] {
        assert_eq!(view.approval(button, picked), Err(Declined::Unavailable));
    }
}

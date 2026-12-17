use std::fs::{self, File};
use std::num::NonZeroUsize;
use std::os::fd::AsRawFd;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use yw_secret::model::{AbsolutePath, BoundFile, BoundUse, Digest, Fixed, ShownText};
use yw_secret::ports::{BindProblem, FileProblem, InterpreterProblem};

use super::bench::{Ask, Bench};
use super::support::{in_time, make_pipe, set_bits};

/// The real path of a program every machine has.
fn system(program: &str) -> PathBuf {
    fs::canonicalize(program).unwrap()
}

fn file_at(path: &Path) -> BoundFile {
    BoundFile {
        real_path: AbsolutePath::from_path(path).unwrap(),
        digest: Digest::of(&fs::read(path).unwrap()),
    }
}

/// Binds beside the test, so that a hang fails.
fn bind(bench: &Arc<Bench>, ask: &Ask) -> Result<BoundUse, BindProblem> {
    let (bench, ask) = (bench.clone(), ask.clone());
    in_time(move || bench.bind(&ask))
}

#[test]
fn a_program_is_found_by_its_path_from_the_folder_or_by_its_name_in_the_constant_places() {
    let bench = Bench::new();
    let tool = bench.recipient("tool");
    symlink(&tool, bench.folder.join("link")).unwrap();
    // A name alone is never looked up in the folder.
    bench.recipient("cat");
    let cat = ["/usr/bin/cat", "/bin/cat"]
        .into_iter()
        .find(|path| Path::new(path).exists())
        .unwrap();

    for (word, expected) in [
        (tool.to_str().unwrap(), &tool),
        ("./tool", &tool),
        ("../work/link", &tool),
        ("cat", &system(cat)),
    ] {
        let bound = bind(&bench, &Ask::new(word, &[])).unwrap();
        assert_eq!(*bound.program(), file_at(expected), "{word}");
        assert_eq!(bound.script(), None, "{word}");
        assert_eq!(bound.folder().as_path(), bench.folder, "{word}");
    }
}

#[test]
fn what_is_no_program_to_run_is_refused_with_the_reason() {
    let bench = Bench::new();
    bench.file("text", "not to be run");
    fs::create_dir(bench.folder.join("directory")).unwrap();
    make_pipe(&bench.folder.join("pipe"));
    set_bits(&bench.recipient("closed"), 0o300);
    symlink("circle", bench.folder.join("circle")).unwrap();
    for (program, expected) in [
        ("./missing", FileProblem::Missing),
        ("no-such-program-anywhere", FileProblem::Missing),
        ("./circle", FileProblem::Missing),
        ("./text/below", FileProblem::Missing),
        ("./directory", FileProblem::WrongKind),
        ("./pipe", FileProblem::WrongKind),
        ("./text", FileProblem::NotExecutable),
        ("./closed", FileProblem::Unreadable),
    ] {
        let problem = BindProblem::Program {
            program: program.to_owned(),
            why: expected,
        };
        assert_eq!(bind(&bench, &Ask::new(program, &[])), Err(problem));
    }
}

#[test]
fn the_first_line_of_a_script_names_its_interpreter_and_at_most_one_argument() {
    let bench = Bench::new();
    // Not the one `env` is to find.
    bench.recipient("sh");
    for (line, argument) in [
        ("#!/bin/sh\n", None),
        ("#! /bin/sh \t-eu \nexit", Some("-eu")),
        ("#!/bin/sh", None),
        ("#!/usr/bin/env sh\n", None),
    ] {
        bench.program("script", line);
        let bound = bind(&bench, &Ask::new("./script", &[])).unwrap();
        let script = bound.script().unwrap();
        assert_eq!(*bound.program(), file_at(&bench.folder.join("script")));
        assert_eq!(script.interpreter.file, file_at(&system("/bin/sh")));
        assert_eq!(script.interpreter.argument.as_deref(), argument, "{line:?}");
        assert_eq!(script.text.text(), Some(line));
    }
}

#[test]
fn a_first_line_of_any_other_form_is_refused() {
    let bench = Bench::new();
    let long = format!("#!/bin/sh {}\n", "x".repeat(100_000));
    for line in [
        "#!\n",
        "#!sh\n",
        "#!/bin/sh -e -u\n",
        "#!/bin/sh\r\n",
        "#!/usr/bin/env\n",
        "#!/usr/bin/env -S sh\n",
        "#!/usr/bin/env -i\n",
        "#!/usr/bin/env A=b\n",
        "#!/usr/bin/env ./sh\n",
        // The system would give both of these to a shell, by their path.
        "echo a script without a first line of its own\n",
        "",
        &long,
    ] {
        bench.program("script", line);
        let problem = BindProblem::Interpreter {
            program: "./script".to_owned(),
            why: InterpreterProblem::Line,
        };
        let shown: String = line.chars().take(40).collect();
        assert_eq!(
            bind(&bench, &Ask::new("./script", &[])),
            Err(problem),
            "{shown:?}"
        );
    }
}

#[test]
fn an_interpreter_is_a_program_that_is_known_to_take_a_script_without_a_name() {
    let bench = Bench::new();
    let refused = |interpreter: &Path| {
        let interpreter = interpreter.to_str().unwrap().to_owned();
        bench.program("script", format!("#!{interpreter}\n"));
        match bind(&bench, &Ask::new("./script", &[])) {
            Ok(_) => None,
            Err(BindProblem::Interpreter { why, .. }) => Some(why),
            Err(other) => panic!("{other}"),
        }
    };
    let name = |path: &Path| path.to_str().unwrap().to_owned();

    let missing = bench.folder.join("bash");
    let expected = InterpreterProblem::File {
        interpreter: name(&missing),
        why: FileProblem::Missing,
    };
    assert_eq!(refused(&missing), Some(expected));

    let script = bench.program("sh", "#!/bin/sh\n");
    let expected = InterpreterProblem::Script {
        interpreter: name(&script),
    };
    assert_eq!(refused(&script), Some(expected));

    // Its version does not count, and neither does the name of a link to it.
    let versioned = bench.recipient("python3.14");
    assert_eq!(refused(&versioned), None);
    let strange = bench.recipient("strange2.0");
    let link = bench.folder.join("zsh");
    symlink(&strange, &link).unwrap();
    for path in [&strange, &link] {
        let expected = InterpreterProblem::Unknown {
            interpreter: "strange2.0".to_owned(),
        };
        assert_eq!(refused(path), Some(expected));
    }
}

#[test]
fn a_fixed_argument_that_names_a_file_is_read_and_a_free_one_is_not_looked_at() {
    let bench = Bench::new();
    bench.recipient("tool");
    let settings = bench.file("settings", "colour = blue");
    symlink("settings", bench.folder.join("--link")).unwrap();
    make_pipe(&bench.folder.join("pipe"));
    set_bits(&bench.file("closed", "colour = red"), 0);
    let arguments = [
        "settings",
        "--link",
        "--file=settings",
        "missing",
        "",
        "pipe",
        "closed",
    ];
    let mut ask = Ask::new("./tool", &arguments);
    ask.free = 1;

    let bound = bind(&bench, &ask).unwrap();
    assert_eq!(bound.fixed(), Fixed::First(NonZeroUsize::new(6).unwrap()));
    let files: Vec<_> = bound
        .fixed_arguments()
        .iter()
        .map(|argument| argument.file().cloned())
        .collect();
    let found = Some(file_at(&settings));
    assert_eq!(files, [found.clone(), found, None, None, None, None]);
    assert_eq!(bound.free_arguments(), ["closed"]);

    // A file that is there and cannot be read is no text: its content could be put back later.
    fs::create_dir(bench.folder.join("shut")).unwrap();
    bench.file("shut/file", "colour = green");
    set_bits(&bench.folder.join("shut"), 0);
    for word in ["closed", "shut/file"] {
        let problem = BindProblem::File {
            file: word.to_owned(),
            why: FileProblem::Unreadable,
        };
        let found = bind(&bench, &Ask::new("./tool", &[word]));
        assert_eq!(found, Err(problem));
    }
    set_bits(&bench.folder.join("shut"), 0o700);
}

#[test]
fn an_argument_that_names_a_descriptor_is_never_one_of_this_process() {
    let bench = Bench::new();
    bench.recipient("tool");
    let other = bench.file("other", "what another run is given");
    let opened = File::open(&other).unwrap();
    let number = opened.as_raw_fd().to_string();
    // macOS puts the name of the file in the place of the number when it says where that leads.
    fs::rename(&other, bench.folder.join(&number)).unwrap();
    let word = format!("/dev/fd/{number}");
    let bound = bind(&bench, &Ask::new("./tool", &[&word])).unwrap();
    assert_eq!(bound.fixed_arguments()[0].file(), None);
}

#[test]
fn every_file_of_the_shape_is_bound_by_its_real_path_or_the_request_is_refused() {
    let bench = Bench::new();
    bench.recipient("tool");
    let settings = bench.file("settings", "colour = blue");
    let link = bench.folder.join("link");
    symlink(&settings, &link).unwrap();
    let mut ask = Ask::new("./tool", &[]);
    ask.bind = vec![link];
    let bound = bind(&bench, &ask).unwrap();
    assert_eq!(
        bound.bound().iter().collect::<Vec<_>>(),
        [&file_at(&settings)]
    );

    fs::remove_file(&settings).unwrap();
    let problem = BindProblem::File {
        file: ask.bind[0].to_str().unwrap().to_owned(),
        why: FileProblem::Missing,
    };
    assert_eq!(bind(&bench, &ask), Err(problem));
}

#[test]
fn the_text_that_is_shown_is_the_one_the_digest_was_made_of() {
    let bench = Bench::new();
    let contents = ["a".repeat(60_000), "b".repeat(60_000)];
    let script = contents.clone().map(|text| format!("#!/bin/sh\n# {text}"));
    let (next, done) = (bench.folder.join("next"), AtomicBool::new(false));
    let replace = |index: usize| {
        for (name, text) in [("script", &script), ("file", &contents)] {
            fs::write(&next, &text[index]).unwrap();
            set_bits(&next, 0o755);
            fs::rename(&next, bench.folder.join(name)).unwrap();
        }
    };
    replace(0);
    let (program, argument) = (Ask::new("./script", &[]), Ask::new("/bin/sh", &["file"]));
    thread::scope(|scope| {
        scope.spawn(|| {
            for index in [1, 0].into_iter().cycle() {
                if done.load(Ordering::Relaxed) {
                    break;
                }
                replace(index);
            }
        });
        let pairs: Vec<_> = (0..200)
            .map(|_| {
                // A problem is looked at once the other thread was told to stop.
                (bench.bind(&program), bench.bind(&argument))
            })
            .collect();
        done.store(true, Ordering::Relaxed);
        for (script, file) in pairs {
            let (script, file) = (script.unwrap(), file.unwrap());
            let shown = script.script().unwrap().text.text().unwrap().as_bytes();
            assert_eq!(Digest::of(shown), script.program().digest);
            let file = &file.fixed_arguments()[0];
            let shown = file.shown().unwrap().text().unwrap().as_bytes();
            assert_eq!(Digest::of(shown), file.file().unwrap().digest);
        }
    });
}

#[test]
fn the_texts_of_a_request_are_kept_up_to_one_limit_for_all_of_them() {
    let bench = Bench::new();
    let third = ShownText::MAX_BYTES / 3;
    let script = format!("#!/bin/sh\n{}", "a".repeat(third));
    bench.program("script", &script);
    // What is no text takes nothing of what can be shown.
    bench.file("picture", [0xff; 1000]);
    bench.file("long", "b".repeat(3 * third));
    bench.file("after", "c".repeat(500));
    let ask = Ask::new("./script", &["picture", "long", "after"]);
    let bound = bind(&bench, &ask).unwrap();

    assert_eq!(bound.script().unwrap().text.text(), Some(script.as_str()));
    let shown: Vec<_> = bound
        .fixed_arguments()
        .iter()
        .map(|argument| argument.shown().unwrap())
        .map(|shown| (shown.text().map(str::len), shown.left_out()))
        .collect();
    let rest = ShownText::MAX_BYTES - script.len();
    let left_out = (3 * third - rest) as u64;
    assert_eq!(
        shown,
        [(None, 1000), (Some(rest), left_out), (Some(0), 500)]
    );
}

#[test]
fn a_file_without_an_end_is_refused_and_not_read_for_ever() {
    let bench = Bench::new();
    bench.recipient("tool");
    // Not under the folder all tests use: it may be in memory, where such a file takes its whole length.
    let elsewhere = tempfile::tempdir_in("/tmp").unwrap();
    let path = elsewhere.path().join("huge");
    File::create(&path).unwrap().set_len(1 << 40).unwrap();
    let huge = path.to_str().unwrap();
    let problem = BindProblem::File {
        file: huge.to_owned(),
        why: FileProblem::TooLarge,
    };
    assert_eq!(bind(&bench, &Ask::new("./tool", &[huge])), Err(problem));
}

#[test]
fn a_folder_that_is_none_is_refused() {
    for (plant, expected) in [
        (None, FileProblem::Missing),
        (Some("a file"), FileProblem::WrongKind),
    ] {
        let bench = Bench::new();
        fs::remove_dir(&bench.folder).unwrap();
        if let Some(text) = plant {
            fs::write(&bench.folder, text).unwrap();
        }
        let problem = BindProblem::Folder {
            folder: AbsolutePath::from_path(&bench.folder).unwrap(),
            why: expected,
        };
        assert_eq!(bind(&bench, &Ask::new("cat", &[])), Err(problem));
    }
}

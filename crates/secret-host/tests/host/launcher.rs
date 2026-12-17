use std::collections::BTreeSet;
use std::error::Error;
use std::fs::{self, File};
use std::os::unix::fs::{MetadataExt, symlink};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use yw_secret::model::{Delivery, Ended, Outcome, ProcessId, ProgramOutput, StreamEnd};
use yw_secret::ports::{LaunchError, Processes, Withdrawal};
use yw_secret_host::{Account, KernelProcesses};

use super::bench::{
    Ask, Bench, Given, ONE, ended, read_pipe, reported, shared_temporary, text, variables,
    write_pipe,
};
use super::support::{in_time, make_pipe, set_bits};

const SEARCH_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin:/usr/local/bin:/opt/homebrew/bin";

/// The variables every program of `bench` finds, but for the folder of its own.
fn fixed_environment(bench: &Bench) -> BTreeSet<String> {
    let account = Account::current().unwrap();
    let home = bench.home.path.display();
    let shell = account.shell().display();
    BTreeSet::from([
        format!("HOME={home}"),
        format!("USER={}", account.name()),
        format!("LOGNAME={}", account.name()),
        format!("SHELL={shell}"),
        format!("PATH={SEARCH_PATH}"),
        "LANG=en_US.UTF-8".to_owned(),
        "xcrun_nocache=1".to_owned(),
    ])
}

/// What the program found beside the fixed environment, once its own folder was taken out too.
fn beyond_the_fixed(bench: &Bench, outcome: &Outcome) -> Vec<String> {
    let mut found: BTreeSet<String> = variables(outcome).into_iter().map(str::to_owned).collect();
    for expected in fixed_environment(bench) {
        assert!(found.remove(&expected), "{expected} is missing");
    }
    let folder = found
        .iter()
        .find(|variable| variable.starts_with("TMPDIR="))
        .cloned()
        .unwrap();
    assert_eq!(
        Path::new(&folder["TMPDIR=".len()..]).parent(),
        Some(&*shared_temporary())
    );
    found.remove(&folder);
    found.into_iter().collect()
}

#[test]
fn each_value_comes_through_a_descriptor_of_its_own_that_ends() {
    let bench = Bench::new();
    let tool = bench.recipient("tool");
    let longest: &'static str = "v".repeat(8192).leak();
    let given: [Given; 3] = [
        ("LONGEST", "a-long-one", longest),
        ("SAME", "deploy-token", "made-up value"),
        ("TOKEN", "deploy-token", "made-up value"),
    ];
    let ask = Ask::new("./tool", &["report", "two words", ""]).given(&given);
    let outcome = bench.run(&ask, Delivery::Descriptor);

    assert_eq!(outcome.ended, Ended::Status(0));
    let path = tool.to_str().unwrap();
    assert_eq!(
        reported(&outcome, "argument"),
        [path, "report", "two words", ""]
    );
    assert_eq!(
        reported(&outcome, "folder"),
        [bench.folder.to_str().unwrap()]
    );
    assert_eq!(reported(&outcome, "input"), ["0"]);
    assert_eq!(
        beyond_the_fixed(&bench, &outcome),
        [
            "YW_SECRET_FD_LONGEST=3",
            "YW_SECRET_FD_SAME=4",
            "YW_SECRET_FD_TOKEN=5"
        ]
    );
    assert_eq!(
        reported(&outcome, "value"),
        given.map(|(variable, _, value)| format!("{variable}={value}"))
    );
}

#[test]
fn a_value_comes_under_its_own_name_when_the_environment_was_chosen() {
    let bench = Bench::new();
    bench.recipient("tool");
    let outcome = bench.run(&Ask::new("./tool", &["report"]), Delivery::Environment);
    assert_eq!(beyond_the_fixed(&bench, &outcome), ["TOKEN=made-up value"]);
}

#[test]
fn runs_at_once_each_get_the_value_that_is_theirs() {
    let bench = Bench::new();
    bench.recipient("tool");
    in_time(move || {
        thread::scope(|scope| {
            for runner in 0..6 {
                let bench = &bench;
                scope.spawn(move || {
                    for turn in 0..10 {
                        let mut ask = Ask::new("./tool", &["report"]);
                        ask.secrets[0].2 = format!("value {runner} {turn}");
                        let bound = bench.bind(&ask).unwrap();
                        let outcome = bench
                            .launch(&bound, &ask, Delivery::Descriptor, &Withdrawal::default())
                            .unwrap();
                        let expected = format!("TOKEN=value {runner} {turn}");
                        assert_eq!(reported(&outcome, "value"), [expected]);
                    }
                });
            }
        });
    });
}

#[test]
fn a_running_script_cannot_be_changed_by_anyone() {
    for rights in [0o755, 0o555] {
        let bench = Bench::new();
        let (ready, go) = (bench.pipe("ready"), bench.pipe("go"));
        let mark = "a text that is in this script alone";
        let script = bench.program(
            "script",
            format!("#!/bin/sh\necho x >ready\nread x <go\n# {mark}\necho $# \"$2\" as approved\n"),
        );
        set_bits(&script, rights);
        let ask = Ask::new("./script", &["one", "two words"]);
        let bound = bench.bind(&ask).unwrap();
        let run = bench.start(bound, &ask, &Withdrawal::default());
        read_pipe(&ready);

        let files: Vec<_> = bench.in_runs();
        assert!(!files.is_empty(), "the run has a folder of its own");
        for file in files.iter().filter(|path| path.is_file()) {
            let content = fs::read(file).unwrap();
            let found = content
                .windows(mark.len())
                .any(|part| part == mark.as_bytes());
            assert!(!found, "{} can be changed", file.display());
        }
        set_bits(&script, 0o755);
        fs::write(&script, "#!/bin/sh\n#####################\necho another\n").unwrap();
        write_pipe(&go, "x\n");

        let outcome = ended(run).unwrap();
        assert_eq!(text(&outcome.output.stderr), "");
        assert_eq!(text(&outcome.output.stdout), "2 two words as approved\n");
        assert_eq!(bench.in_runs(), Vec::<PathBuf>::new(), "nothing is left");
    }
}

#[test]
fn what_the_user_could_change_runs_from_a_private_copy_and_the_rest_from_its_place() {
    let bench = Bench::new();
    // Of these the user owns two that nobody may write to: they could give themselves the right.
    let program = bench.recipient("sh");
    set_bits(&program, 0o555);
    let writable = bench.file("settings.toml", "colour = blue");
    let read_only = bench.file("other.toml", "colour = red");
    set_bits(&read_only, 0o444);
    symlink("/etc/hosts", bench.folder.join("hosts")).unwrap();
    // The last word is as good as the real path, and stays: it may be meant for another machine.
    let ask = Ask::new(
        "./sh",
        &["settings.toml", "other.toml", "hosts", "/etc/hosts"],
    );
    let outcome = bench.run(&ask, Delivery::Descriptor);

    let runs = bench.runs_folder();
    let [started] = reported(&outcome, "program")[..] else {
        panic!("{outcome:?}");
    };
    assert!(Path::new(started).starts_with(&runs), "{started}");
    let arguments = reported(&outcome, "argument");
    assert_eq!(arguments[0], program.to_str().unwrap());
    for (argument, original) in arguments[1..3].iter().zip([&writable, &read_only]) {
        assert!(Path::new(argument).starts_with(&runs), "{argument}");
        assert_eq!(Path::new(argument).file_name(), original.file_name());
    }
    let hosts = fs::canonicalize("/etc/hosts").unwrap();
    assert_eq!(arguments[3..], [hosts.to_str().unwrap(), "/etc/hosts"]);

    // The same for an interpreter, and what the copies hold and allow.
    bench.program("script", format!("#!{} -e\n", program.display()));
    let outcome = bench.run(&Ask::new("./script", &["x"]), Delivery::Descriptor);
    let arguments = reported(&outcome, "argument");
    assert_eq!(
        arguments,
        [program.to_str().unwrap(), "-e", "/dev/fd/4", "x"]
    );
    assert!(Path::new(reported(&outcome, "program")[0]).starts_with(&runs));

    let script = "#!/bin/sh\ncat \"$1\"; echo; test -w \"$1\" || echo closed\n";
    bench.program("reader", script);
    let ask = Ask::new("./reader", &["settings.toml"]);
    let outcome = bench.run(&ask, Delivery::Descriptor);
    assert_eq!(text(&outcome.output.stdout), "colour = blue\nclosed\n");
}

/// A script of the system that does what its own name says, so it has to keep it.
#[cfg(target_os = "macos")]
#[test]
fn a_script_nobody_could_change_keeps_its_name() {
    let bench = Bench::new();
    let outcome = bench.run(&Ask::new("umask", &["-S"]), Delivery::Descriptor);
    assert_eq!(text(&outcome.output.stderr), "");
    assert!(text(&outcome.output.stdout).starts_with("u="));
}

/// What a row does to the files between the approval and the start.
type Change = fn(&Bench);

#[test]
fn nothing_starts_once_anything_of_the_use_is_not_what_was_approved() {
    fn rewrite(bench: &Bench, name: &str) {
        let path = bench.folder.join(name);
        let mut content = fs::read(&path).unwrap();
        let last = content.last_mut().unwrap();
        *last ^= 1;
        set_bits(&path, 0o755);
        fs::write(path, content).unwrap();
    }
    fn exchange(bench: &Bench, name: &str, put: impl FnOnce(&Path, &Path)) {
        let path = bench.folder.join(name);
        let aside = bench.home.path.join("aside");
        fs::rename(&path, &aside).unwrap();
        put(&aside, &path);
    }
    let rows: [(&str, &str, Change); 11] = [
        ("the script", "script", |bench| rewrite(bench, "script")),
        ("the interpreter", "sh", |bench| rewrite(bench, "sh")),
        ("the file of an argument", "file", |bench| {
            rewrite(bench, "file")
        }),
        ("a bound file", "bound", |bench| rewrite(bench, "bound")),
        ("a file that grew", "bound", |bench| {
            let path = bench.folder.join("bound");
            let longer = [fs::read(&path).unwrap(), b"more".to_vec()].concat();
            fs::write(path, longer).unwrap();
        }),
        ("a file that is gone", "bound", |bench| {
            fs::remove_file(bench.folder.join("bound")).unwrap();
        }),
        ("a link to the same content", "file", |bench| {
            exchange(bench, "file", |aside, path| symlink(aside, path).unwrap());
        }),
        ("a pipe", "bound", |bench| {
            exchange(bench, "bound", |_, path| make_pipe(path));
        }),
        ("a folder", "file", |bench| {
            exchange(bench, "file", |_, path| fs::create_dir(path).unwrap());
        }),
        ("a file that can be read no more", "bound", |bench| {
            set_bits(&bench.folder.join("bound"), 0);
        }),
        ("a word that was no file", "later", |bench| {
            bench.file("later", "what nobody has seen");
        }),
    ];
    for (case, changed, change) in rows {
        let bench = Bench::new();
        let interpreter = bench.recipient("sh");
        bench.program("script", format!("#!{}\n#", interpreter.display()));
        bench.file("file", "colour = blue");
        bench.file("bound", "colour = red");
        let mut ask = Ask::new("./script", &["report", "file", "later"]);
        ask.bind = vec![bench.folder.join("bound")];
        let bound = bench.bind(&ask).unwrap();
        change(&bench);
        let run = bench.start(bound, &ask, &Withdrawal::default());

        let problem = ended(run).unwrap_err();
        let LaunchError::Changed(path) = problem else {
            panic!("{case}: {problem:?}");
        };
        assert_eq!(path.as_path(), bench.folder.join(changed), "{case}");
        assert_eq!(bench.in_runs(), Vec::<PathBuf>::new(), "{case}");
    }
}

#[test]
fn nothing_starts_in_a_folder_that_became_a_link() {
    let bench = Bench::new();
    let ask = Ask::new("/bin/cat", &[]);
    let bound = bench.bind(&ask).unwrap();
    let aside = bench.home.path.join("aside");
    fs::rename(&bench.folder, &aside).unwrap();
    symlink(&aside, &bench.folder).unwrap();
    let problem = ended(bench.start(bound, &ask, &Withdrawal::default())).unwrap_err();
    assert!(matches!(problem, LaunchError::Changed(path) if path.as_path() == bench.folder));
}

#[test]
fn a_program_that_is_no_script_does_not_start_once_it_changed() {
    let bench = Bench::new();
    let tool = bench.recipient("tool");
    let ask = Ask::new("./tool", &["report"]);
    let bound = bench.bind(&ask).unwrap();
    let mut content = fs::read(&tool).unwrap();
    content.push(0);
    fs::write(&tool, content).unwrap();
    let problem = ended(bench.start(bound, &ask, &Withdrawal::default())).unwrap_err();
    assert!(matches!(problem, LaunchError::Changed(path) if path.as_path() == tool));
}

#[test]
fn a_free_argument_may_name_a_file_that_changes() {
    let bench = Bench::new();
    let later = bench.file("later", "one");
    let mut ask = Ask::new("/bin/cat", &["/etc/hosts", "later"]);
    ask.free = 1;
    let bound = bench.bind(&ask).unwrap();
    fs::write(&later, "another").unwrap();
    let outcome = ended(bench.start(bound, &ask, &Withdrawal::default())).unwrap();
    let hosts = fs::read_to_string("/etc/hosts").unwrap();
    assert_eq!(text(&outcome.output.stdout), format!("{hosts}another"));
}

#[test]
fn a_program_the_system_does_not_start_is_no_outcome_and_the_reason_holds_no_value() {
    let bench = Bench::new();
    let ask = Ask::new("/bin/cat", &[]);
    for delivery in [Delivery::Descriptor, Delivery::Environment] {
        let bound = bench.bind(&ask).unwrap();
        // It is the same folder still, and nobody may go into it.
        set_bits(&bench.folder, 0o600);
        let bench_there = bench.clone();
        let asked = ask.clone();
        let problem =
            in_time(move || bench_there.launch(&bound, &asked, delivery, &Withdrawal::default()))
                .unwrap_err();
        set_bits(&bench.folder, 0o700);
        let mut said = format!("{problem:?} {problem}");
        let mut source = problem.source();
        while let Some(error) = source {
            said += &format!(" {error:?} {error}");
            source = error.source();
        }
        assert!(!said.contains(ONE[0].2), "{said}");
        assert!(matches!(problem, LaunchError::NotStarted(_)), "{said}");
        assert_eq!(bench.in_runs(), Vec::<PathBuf>::new());
    }
}

#[test]
fn the_two_streams_are_kept_apart_up_to_one_limit_for_both() {
    let bench = Bench::new();
    bench.recipient("tool");
    let most = ProgramOutput::MAX_BYTES;
    let written = |to_stdout: usize, to_stderr: usize| {
        let counts = [to_stdout.to_string(), to_stderr.to_string()];
        let ask = Ask::new("./tool", &["write", &counts[0], &counts[1]]);
        let output = bench.run(&ask, Delivery::Descriptor).output;
        let count = |stream: &[u8], byte: u8| {
            assert!(stream.iter().all(|found| *found == byte), "they are mixed");
            stream.len()
        };
        (
            (count(&output.stdout.bytes, b'o'), output.stdout.end),
            (count(&output.stderr.bytes, b'e'), output.stderr.end),
        )
    };
    let to_the_limit = written(most - 1000, 1000);
    let whole = StreamEnd::Whole;
    assert_eq!(to_the_limit, ((most - 1000, whole), (1000, whole)));

    let ((stdout, stdout_end), (stderr, stderr_end)) = written(2 * most, 2 * most);
    assert_eq!(stdout + stderr, most);
    assert_eq!([stdout_end, stderr_end], [StreamEnd::RoomRanOut; 2]);
}

#[test]
fn a_child_left_behind_with_the_output_does_not_keep_the_run_open() {
    let bench = Bench::new();
    let go = bench.pipe("go");
    let script = "#!/bin/sh\n{ read x <go; echo late; } &\necho done; exit 3\n";
    bench.program("script", script);
    let before = Instant::now();
    let outcome = bench.run(&Ask::new("./script", &[]), Delivery::Descriptor);
    let took = before.elapsed();
    write_pipe(&go, "x\n");

    assert_eq!(outcome.ended, Ended::Status(3));
    assert_eq!(text(&outcome.output.stdout), "done\n");
    let ends = [&outcome.output.stdout, &outcome.output.stderr].map(|stream| stream.end);
    assert_eq!(ends, [StreamEnd::StillHeld; 2]);
    assert!(took >= Duration::from_secs(2), "{took:?}");
    assert!(took < Duration::from_secs(10), "{took:?}");
}

/// A write of more than a pipe holds goes into it in pieces, so the end of the run can fall into one.
#[test]
fn a_child_that_still_writes_when_the_run_ends_is_told_from_one_that_only_holds_the_output() {
    let bench = Bench::new();
    let script = "#!/bin/sh\n\
        { while echo more; do sleep 0.05; done; } 2>/dev/null &\n\
        echo done >&2\n";
    bench.program("script", script);
    let outcome = bench.run(&Ask::new("./script", &[]), Delivery::Descriptor);

    assert!(text(&outcome.output.stdout).starts_with("more\nmore\n"));
    assert_eq!(outcome.output.stdout.end, StreamEnd::StillWritten);
    assert_eq!(text(&outcome.output.stderr), "done\n");
    assert_eq!(outcome.output.stderr.end, StreamEnd::Whole);
}

#[test]
fn a_program_that_closes_its_output_is_waited_for() {
    let bench = Bench::new();
    let go = bench.pipe("go");
    let script = "#!/bin/sh\nexec >&- 2>&-\nread x <go\nexit 7\n";
    bench.program("script", script);
    let ask = Ask::new("./script", &[]);
    let bound = bench.bind(&ask).unwrap();
    let run = bench.start(bound, &ask, &Withdrawal::default());
    write_pipe(&go, "x\n");
    let outcome = ended(run).unwrap();
    assert_eq!(outcome.ended, Ended::Status(7));
    assert_eq!(outcome.output.stdout.end, StreamEnd::Whole);
}

#[test]
fn when_the_one_who_asked_is_gone_the_whole_group_ends() {
    const TERM: i32 = 15;
    const KILL: i32 = 9;
    // Whether the program, and the child it started, ignore the signal to end.
    let rows = [
        ("neither", "", "", Ended::Signal(TERM)),
        ("the program", "trap '' TERM;", "", Ended::Signal(KILL)),
        ("its child", "", "trap '' TERM;", Ended::Signal(TERM)),
    ];
    for (who, program, child, expected) in rows {
        let bench = Bench::new();
        // One for each: what is written while the reader of the other's word leaves would be lost.
        let ready = ["child ready", "program ready"].map(|name| bench.pipe(name));
        bench.pipe("never");
        // Neither holds the output, so nothing but the group says that the child is there.
        let script = format!(
            "#!/bin/sh\n\
             exec >&- 2>&-\n\
             trap - TERM\n\
             ( {child} echo x >'child ready'; read x <never ) &\n\
             echo $! >child\n\
             {program} echo x >'program ready'\n\
             while :; do read x <never; done\n"
        );
        bench.program("script", script);
        let ask = Ask::new("./script", &[]);
        let bound = bench.bind(&ask).unwrap();
        let withdrawal = Withdrawal::default();
        let run = bench.start(bound, &ask, &withdrawal);
        for pipe in &ready {
            read_pipe(pipe);
        }
        let number = fs::read_to_string(bench.folder.join("child")).unwrap();
        let child = ProcessId::new(number.trim().parse().unwrap()).unwrap();
        let processes = KernelProcesses::new();
        assert!(processes.identify(child).is_some(), "{who}");

        let before = Instant::now();
        withdrawal.withdraw();
        let outcome = ended(run).unwrap();
        let took = before.elapsed();

        assert_eq!(outcome.ended, expected, "{who}");
        assert_eq!(processes.identify(child), None, "{who}");
        if who == "neither" && cfg!(target_os = "macos") {
            assert!(took < Duration::from_secs(4), "{who}: {took:?}");
        }
        if who != "neither" {
            assert!(took >= Duration::from_secs(5), "{who}: {took:?}");
        }
    }
}

#[test]
fn nothing_starts_for_one_who_is_gone_already() {
    let bench = Bench::new();
    bench.program("script", "#!/bin/sh\necho x >started\n");
    let ask = Ask::new("./script", &[]);
    let bound = bench.bind(&ask).unwrap();
    let withdrawal = Withdrawal::default();
    withdrawal.withdraw();
    let run = bench.start(bound, &ask, &withdrawal);
    assert!(matches!(ended(run), Err(LaunchError::Withdrawn)));
    assert!(!bench.folder.join("started").exists());
}

/// Waits until a descriptor of this process, which the launcher runs in, is of the file at `path`, or
/// until none is.
fn wait_for_open(path: &Path, open: bool) {
    let file = fs::metadata(path).unwrap();
    let limit = Instant::now() + Duration::from_secs(20);
    loop {
        let found = fs::read_dir("/dev/fd").unwrap().any(|entry| {
            fs::metadata(entry.unwrap().path())
                .is_ok_and(|found| found.ino() == file.ino() && found.len() == file.len())
        });
        if found == open {
            return;
        }
        assert!(Instant::now() < limit, "{} open: {open}", path.display());
    }
}

#[test]
fn a_file_that_changes_while_the_others_are_read_for_the_last_time_is_noticed() {
    let bench = Bench::new();
    bench.recipient("tool");
    // They are read in this order. The first gives the test time to see the last one closed between
    // the two times, and the last one is read long enough for the one before it to change meanwhile.
    let [first, changed, last] = ["1", "2", "3"].map(|name| bench.file(name, "colour = blue"));
    for (path, length) in [(&first, 30 << 20), (&last, 100 << 20)] {
        File::create(path).unwrap().set_len(length).unwrap();
    }
    let mut ask = Ask::new("./tool", &["report"]);
    ask.bind = vec![first, changed.clone(), last.clone()];
    let bound = bench.bind(&ask).unwrap();

    let run = bench.start(bound, &ask, &Withdrawal::default());
    wait_for_open(&last, true);
    wait_for_open(&last, false);
    wait_for_open(&last, true);
    fs::write(&changed, "colour = grey").unwrap();
    let problem = ended(run).unwrap_err();
    assert!(
        matches!(&problem, LaunchError::Changed(path) if path.as_path() == changed),
        "{problem:?}"
    );
}

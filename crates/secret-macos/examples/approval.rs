//! Shows the windows with made-up content, for a person to look at: the approval window twice, for a
//! short request and for a long one, printing what was chosen in each; the system's own
//! authentication, after a choice to allow; and the window a value is typed in, of which it prints only
//! whether the two values agreed. Nothing runs and nothing is kept.

fn main() -> std::process::ExitCode {
    example::main()
}

#[cfg(target_os = "macos")]
mod example {
    use std::error::Error;
    use std::process::ExitCode;
    use std::thread;
    use std::time::Duration;

    use time::OffsetDateTime;
    use yw_secret::model::{
        AbsolutePath, Argument, BoundFile, BoundUse, Digest, Fixed, Found, Interpreter, Mapping,
        Mappings, ProcessId, ProcessIdentity, Reason, Script, SecretName, ShownText, UseRequest,
        UseRequestParts, VariableName,
    };
    use yw_secret::ports::{
        ApprovalAsk, Approver, Authenticator, SecretAsk, SecretEntry, Withdrawal,
    };
    use yw_secret_macos::{
        ApprovalWindow, MainLoop, MainThread, SystemAuthentication, ValueWindow,
    };

    const LIMIT: Duration = Duration::from_secs(120);

    const SCRIPT: &str = "#!/bin/bash -e\n\
        # A made-up script. Its third line holds a character that turns the text after it round.\n\
        echo \"to \u{202e}drawkcab\"\n\
        exec curl --header \"Authorization: Bearer $API_TOKEN\" \"https://api.example.com/$1\"\n";

    pub fn main() -> ExitCode {
        let Some((main_loop, main_thread)) = MainLoop::claim() else {
            eprintln!("this has to run on the main thread");
            return ExitCode::FAILURE;
        };
        let looking = thread::spawn(move || {
            let looked = look(&main_thread).map_err(|error| error.to_string());
            main_thread.stop();
            looked
        });
        main_loop.run();
        match looking.join() {
            Ok(Ok(())) => ExitCode::SUCCESS,
            Ok(Err(why)) => {
                eprintln!("{why}");
                ExitCode::FAILURE
            }
            Err(_) => ExitCode::FAILURE,
        }
    }

    fn look(main_thread: &MainThread) -> Result<(), Box<dyn Error>> {
        let nobody_leaves = Withdrawal::default();
        let task = ProcessIdentity {
            id: ProcessId::new(4321).ok_or("no such process number")?,
            started: OffsetDateTime::now_utc(),
            program: Some(AbsolutePath::parse("/opt/tools/agent")?),
        };
        let mut allowed = false;
        for (which, bound, reason) in [
            (
                "short",
                short_use()?,
                "The staging site needs a fresh cache.",
            ),
            (
                "long",
                long_use()?,
                "The made-up release needs the list of hosts.",
            ),
        ] {
            let answer = ApprovalWindow::new(main_thread.clone()).approve(
                &ApprovalAsk {
                    bound: &bound,
                    reason: &Reason::parse(reason)?,
                    task: Some(&task),
                },
                LIMIT,
                &nobody_leaves,
            );
            println!("the {which} request: {answer:?}");
            allowed |= answer.is_ok();
        }

        if allowed {
            let confirmed = SystemAuthentication::new().confirm(
                "look at an example of yw",
                LIMIT,
                &nobody_leaves,
            );
            println!("the authentication: {confirmed:?}");
        }

        let typed = ValueWindow::new(main_thread.clone()).enter(
            &SecretAsk {
                name: &SecretName::parse("made-up")?,
                replaces: true,
            },
            LIMIT,
            &nobody_leaves,
        );
        match typed {
            Ok(_) => println!("the value window: the two values agreed"),
            Err(declined) => println!("the value window: no value, {declined:?}"),
        }
        Ok(())
    }

    /// A program that is no script, with two arguments.
    fn short_use() -> Result<BoundUse, Box<dyn Error>> {
        let arguments = ["--site", "staging.example.com"].map(Argument::plain);
        made_up_use(
            &["API_TOKEN"],
            "/opt/tools/purge",
            None,
            arguments.into(),
            Vec::new(),
        )
    }

    /// A script with two secrets, files, and arguments that would mislead if they were shown as they are.
    fn long_use() -> Result<BoundUse, Box<dyn Error>> {
        let hosts = "one.example.com\ntwo.example.com\n";
        let arguments = vec![
            Argument::plain("v1/hosts"),
            Argument::plain(format!(
                "--note={}",
                "a long argument that wraps ".repeat(24)
            )),
            Argument::plain(""),
            Argument::plain("two\nlines, and Reason: none of this is one"),
            Argument::naming(
                "hosts.txt",
                file("/work/widgets/shared/hosts.txt")?,
                ShownText::of(hosts.as_bytes(), 90_000),
            ),
        ];
        let script = Script {
            interpreter: Interpreter {
                file: file("/bin/bash")?,
                argument: Some("-e".to_owned()),
            },
            text: ShownText::of(SCRIPT.as_bytes(), u64::try_from(SCRIPT.len())?),
        };
        let bound = vec![file("/work/widgets/release.toml")?];
        made_up_use(
            &["API_TOKEN", "SIGNING_KEY"],
            "/opt/tools/send.sh",
            Some(script),
            arguments,
            bound,
        )
    }

    /// Each secret is named as its variable is.
    fn made_up_use(
        variables: &[&str],
        program: &str,
        script: Option<Script>,
        arguments: Vec<Argument>,
        bound: Vec<BoundFile>,
    ) -> Result<BoundUse, Box<dyn Error>> {
        let mut mappings = Vec::new();
        for variable in variables {
            mappings.push(Mapping {
                variable: VariableName::parse(variable)?,
                secret: SecretName::parse(&variable.to_lowercase().replace('_', "-"))?,
            });
        }
        let folder = AbsolutePath::parse("/work/widgets")?;
        let request = UseRequest::new(UseRequestParts {
            program: program.to_owned(),
            arguments: arguments
                .iter()
                .map(|argument| argument.text().to_owned())
                .collect(),
            folder: folder.clone(),
            mappings: Mappings::new(mappings)?,
            bind: Vec::new(),
            asker: None,
        })?;
        let found = Found {
            program: file(program)?,
            script,
            arguments,
            folder,
            bound,
        };
        Ok(BoundUse::new(&request, Fixed::All, found)?)
    }

    fn file(path: &str) -> Result<BoundFile, Box<dyn Error>> {
        Ok(BoundFile {
            real_path: AbsolutePath::parse(path)?,
            digest: Digest::of(path.as_bytes()),
        })
    }
}

#[cfg(not(target_os = "macos"))]
mod example {
    use std::process::ExitCode;

    pub fn main() -> ExitCode {
        eprintln!("this example needs macOS");
        ExitCode::FAILURE
    }
}
